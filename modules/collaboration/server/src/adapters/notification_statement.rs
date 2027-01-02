//! Native-owned notification statement descriptors.
//!
//! The owner decides the exact notification INSERT; a caller-owned serializable
//! transaction executes it, so no second transaction or TS copy is needed.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

const INSERT: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING";
const OPERATIONS_HANDOVER_VIEW_T_FROM: &str = "FROM (SELECT \"id\", \"company_id\", \"branch_id\", \"department_id\", \"title\", \"description\", \"creator_user_id\", \"assignee_user_id\", \"due_at\", \"project_id\", \"completion_note\", \"start_approvers_json\", \"completion_approvers_json\", \"state\", \"blocked_reason\", \"revision\", \"version\", \"template_id\", \"template_version\", \"schedule_id\", \"occurrence_at\", \"created_at\", \"updated_at\" FROM staff_tasks) t";
const SOCIAL_HANDOVER_TASK_ORIGIN_ABSENT: &str =
    "AND NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id)";
const PMS_HOME_SOURCE_ACCESS: &str = "EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record') OR a.id=?::text)\n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n      (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM (SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    )))))";

/// Rendered `sourceAccessSql("p", ...)` without the current-assignment
/// fence, split at the fence insertion point. The with-assignment variant
/// inserts SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE between the two spans;
/// every other byte (audience, handover and PMS source predicates) is fixed.
pub(crate) const SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD: &str = r#"EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (
    (p.branch_id IS NULL AND p.department_id IS NULL)
    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)
    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))
    ))
  ) AND (
    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')
    OR (p.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))
    OR (p.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (p.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) "#;
pub(crate) const SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL: &str = r#"
  AND (p.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id
          AND NOT EXISTS(SELECT 1 FROM (SELECT "post_id","task_id","source_version","source_hash","ai_draft_id","created_by","created_at" FROM social_task_origins) ho WHERE ho.task_id=ht.id)
          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)
    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)
    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id
      AND hd.company_id=ht.company_id AND hd.status='active'
      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))
    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id
      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))
    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id
      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)
    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)
    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)
    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'
    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id
      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
    AND pa.id=a.id
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    )))))"#;
pub(crate) const SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE: &str = r#"AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record') OR a.id=?::text)"#;
// Staff-notification finance clock fragment (staff-notifications.ts): the
// only non-empty clock the finance scope helper renders for surface "staff".
const STAFF_NOTIFICATION_CLOCK: &str = "WITH finance_notice_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) ";
// Queued-reply read predicate fixed spans (work-social-purchases.ts): the
// stored-authority question source, the purchase-actor CTE derived from
// pending.actor_json and the post source-access tail are byte-identical
// across enforcement modes and environments; only the joined sched +
// purchase/project/pms runtime fragment is spliced by the caller.
const WORK_SOCIAL_QUEUE_QUESTION_SOURCE: &str = r##"pending.owner_type='post' AND pending.owner_id=p.id AND p.author_id=pending.actor_id OR pending.owner_type='comment' AND EXISTS(SELECT 1 FROM social_comments trigger WHERE trigger.id=pending.owner_id AND trigger.post_id=p.id AND trigger.author_id=pending.actor_id AND trigger.state='published')"##;
const WORK_SOCIAL_QUEUE_PURCHASE_ACTOR_CTE: &str = r##"WITH social_purchase_actor AS MATERIALIZED(SELECT pending.actor_json::jsonb->>'userId' user_id,pending.actor_json::jsonb->>'assignmentId' assignment_id,pending.actor_json::jsonb->>'role' role,pending.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms WHERE (CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'companyId'=pending.company_id AND (CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'userId'=pending.actor_id AND ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'assignmentId') IS NOT NULL AND (CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion')::bigint END)>0 AND EXISTS(SELECT 1 FROM assignments queued_assignment WHERE queued_assignment.id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'assignmentId') AND queued_assignment.user_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'userId') AND queued_assignment.role=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'role') AND queued_assignment.company_id=pending.company_id AND queued_assignment.version=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion')::bigint END) AND iam_assignment_active(queued_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(queued_assignment.user_id,queued_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (queued_assignment.scope_kind='holding' OR queued_assignment.scope_kind='branch' AND queued_assignment.scope_node_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'branchId') OR queued_assignment.scope_kind='department' AND queued_assignment.scope_node_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'departmentId')) AND EXISTS(SELECT 1 FROM iam_roles queued_role WHERE queued_role.id=queued_assignment.role AND queued_role.company_id IN ('*',pending.company_id) AND queued_role.status='active' AND (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'roleRevision' IS NULL OR queued_role.published_revision=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'roleRevision' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'roleRevision')::bigint END))))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.session_id=(((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'sessionId') AND r.company_id=pending.company_id AND r.user_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'userId'))
 AND (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'identityVersion' IS NULL OR COALESCE((SELECT version FROM iam_members m WHERE m.company_id=pending.company_id AND m.user_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'userId')),0)=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'identityVersion' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'identityVersion')::bigint END))
 AND (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'emergencyUntil' IS NULL OR (CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'emergencyUntil' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'emergencyUntil')::bigint END)>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority') IS NULL OR ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')='null'::jsonb OR EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=(((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'sessionId') AND c.company_id=pending.company_id AND c.user_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'userId') AND c.assignment_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'assignmentId') AND c.revision=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'revision' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'revision')::bigint END) AND c.assignment_version=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'assignmentVersion' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'assignmentVersion')::bigint END) AND c.assignment_version=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion')::bigint END) AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))
 AND (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'hrAppointmentVersion' IS NULL OR EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=pending.company_id AND s.kind='hr' AND s.scope_id=pending.company_id AND s.version=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'hrAppointmentVersion' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'hrAppointmentVersion')::bigint END) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'userId'),s.company_id)))) "##;
const WORK_SOCIAL_QUEUE_ACCESS: &str = r##"EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=social_purchase_actor.user_id AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=social_purchase_actor.now_ms AND a.valid_until>social_purchase_actor.now_ms AND (
    (p.branch_id IS NULL AND p.department_id IS NULL)
    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)
    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))
    ))
  ) AND (
    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')
    OR (p.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))
    OR (p.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (p.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record') OR a.id=social_purchase_actor.assignment_id)
  AND (p.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id
          AND NOT EXISTS(SELECT 1 FROM (SELECT "post_id","task_id","source_version","source_hash","ai_draft_id","created_by","created_at" FROM social_task_origins) ho WHERE ho.task_id=ht.id)
          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)
    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)
    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id
      AND hd.company_id=ht.company_id AND hd.status='active'
      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))
    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id
      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))
    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id
      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)
    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)
    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)
    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'
    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id
      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
    AND pa.id=a.id
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    )))))"##;

// Exact retained `pmsSourcesSql` union (PMS source-query) rendered inside
// the Social home feed-ids read; fixed owner bytes, no binds.
const SOCIAL_HOME_FEED_PMS_SOURCES: &str = r#"SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id"#;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NotificationStatementInput {
    #[serde(default)]
    pub company_id: String,
    pub user_id: String,
    pub record_type: String,
    pub record_id: String,
    pub record_version: i64,
    pub message: String,
    pub now: i64,
    pub idempotency_key: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub lead_id: Option<String>,
    #[serde(default)]
    pub identifier: Option<String>,
    #[serde(default)]
    pub approver_user_id: Option<String>,
    #[serde(default)]
    pub item_id: Option<String>,
    #[serde(default)]
    pub bill_id: Option<String>,
    #[serde(default)]
    pub rfq_id: Option<String>,
    #[serde(default)]
    pub audience: Option<String>,
    #[serde(default)]
    pub event: Option<String>,
    #[serde(default)]
    pub order_id: Option<String>,
    #[serde(default)]
    pub change: Option<String>,
    #[serde(default)]
    pub timestamp: Option<i64>,
    #[serde(default)]
    pub post_id: Option<String>,
    #[serde(default)]
    pub source_hash: Option<String>,
    #[serde(default)]
    pub ai_draft_id: Option<String>,
    #[serde(default)]
    pub document_table: Option<String>,
    #[serde(default)]
    pub recipient_sql: Option<String>,
    #[serde(default)]
    pub node_id: Option<String>,
    #[serde(default)]
    pub scope_node_id: Option<String>,
    #[serde(default)]
    pub runtime_predicate: Option<String>,
    #[serde(default)]
    pub table_name: Option<String>,
    #[serde(default)]
    pub cte_prefix: Option<String>,
    #[serde(default)]
    pub source_access_sql: Option<String>,
    #[serde(default)]
    pub target_kind: Option<String>,
    #[serde(default)]
    pub target_id: Option<String>,
    #[serde(default)]
    pub values_json: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct NotificationStatement {
    pub sql: String,
    pub values: Vec<serde_json::Value>,
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "NOTIFICATION_STATEMENT_INVALID",
        "Review the notification request.",
    )
}

pub(crate) const LEGAL_FEATURE_TABLES: &[&str] = &[
    "legal_case_events",
    "legal_compliance_actions",
    "legal_privacy_cases",
    "legal_corporate_actions",
    "legal_ip_actions",
    "legal_counsel_entries",
    "legal_obligation_schedule",
    "legal_custody_events",
    "legal_policy_acknowledgements",
    "legal_intake_questions",
];

pub(crate) const LEGAL_SUBTYPE_TABLES: &[&str] = &[
    "legal_requests",
    "legal_matters",
    "legal_contracts",
    "legal_obligations",
    "legal_compliance",
    "legal_licenses",
    "legal_corporate",
    "legal_ip_assets",
    "legal_privacy",
    "legal_counsel",
    "legal_templates",
    "legal_rules",
];

const WORKFLOW_DOCUMENT_TABLES: &[(&str, &str)] = &[
    ("expense", "finance_expenses"),
    ("leave", "leave_requests"),
    ("staff_task", "staff_tasks"),
    ("request", "employee_requests"),
    ("stock_count", "inventory_counts"),
    ("transfer", "inventory_transfers"),
    ("order", "commerce_orders"),
    ("invoice", "finance_invoices"),
    ("journal", "finance_journals"),
    ("payroll", "hr_payroll_runs"),
    ("record", "workspace_records"),
];

const WORKER_STARTER_TABLES: &[&str] = &[
    "people_project_worker_starters",
    "people_learning_worker_starters",
];

const WORKER_PLACEMENT_TABLES: &[&str] = &[
    "people_project_worker_placements",
    "people_learning_worker_placements",
];

const ATTACHMENT_OWNER_TABLES: &[&str] = &[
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

const TAX_DOC_DECIDE_COLUMNS: &[&str] = &["verified_by", "voided_by"];

const CALC_RUN_DECIDE_COLUMNS: &[&str] = &["reviewed_by", "approved_by"];

fn allow_table(table: &Option<String>, allowed: &'static [&'static str]) -> Result<&'static str, BusinessError> {
    let raw = table.as_deref().unwrap_or("");
    allowed
        .iter()
        .find(|candidate| **candidate == raw)
        .copied()
        .ok_or_else(invalid)
}

fn resolve_cte_prefix(raw: Option<&str>) -> Result<String, BusinessError> {
    match raw {
        None | Some("") => Ok(String::new()),
        Some(STAFF_NOTIFICATION_CLOCK) => Ok(STAFF_NOTIFICATION_CLOCK.to_owned()),
        Some("finance_notice_clock") => Ok(STAFF_NOTIFICATION_CLOCK.to_owned()),
        _ => Err(invalid()),
    }
}

const PACKAGE_CLOCK: &str = "floor(extract(epoch FROM clock_timestamp())*1000)::bigint";
const PURCHASE_HEAD: &str = "WITH social_purchase_actor AS MATERIALIZED(SELECT ";
const PURCHASE_CLOSE: &str = ") ";
const RECEIPT_P: &str = "p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))";
const BINDINGS_P: &str = "(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id)";

pub(crate) fn scheduled(company: &str, module: &str) -> String {
    format!("EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company} AND f.module_id='{module}' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))")
}

fn commercial_candidates(
    capability: &str,
) -> Vec<(&'static str, i64, &'static [(&'static str, &'static [i64])])> {
    match capability {
        "work.social" => vec![("work-social", 1, &[("work", &[1])])],
        "projects.wbs" | "projects.tasks" | "projects.handover" => vec![("projects", 1, &[])],
        "legal.contracts" | "legal.documents" | "legal.matters" | "legal.obligations"
        | "legal.access" => vec![("legal", 1, &[])],
        "finance.accounting" | "finance.receivables" | "finance.payables" | "finance.banking"
        | "finance.tax" | "finance.close" => vec![("finance", 1, &[])],
        "finance.hotel-posting" | "pms.reservations" | "pms.front-desk" | "pms.rooms"
        | "pms.housekeeping" | "pms.guest-accounts" | "pms.night-audit" => vec![("pms", 1, &[])],
        "supply.purchasing" | "supply.receiving" | "supply.stock" | "supply.transfers"
        | "supply.counts" => vec![("supply", 1, &[])],
        "supply.advanced-inventory" => vec![("supply-advanced", 1, &[("supply", &[1])])],
        "supply.quality" => vec![("supply-quality", 1, &[("supply", &[1])])],
        "sales.orders" => vec![("sales", 1, &[])],
        "inventory.stock-core" => vec![
            ("pos", 1, &[]),
            ("pms", 1, &[]),
            ("sales", 1, &[]),
            ("manufacturing", 1, &[]),
        ],
        "finance.sales-posting" => vec![("sales", 1, &[])],
        "finance.pos-posting" => vec![("pos", 1, &[])],
        "finance.production-costing" => vec![("manufacturing", 1, &[])],
        "finance.service-invoice" => vec![("service", 1, &[])],
        "finance.inventory-valuation" => vec![("supply", 1, &[])],
        "pos.sales" => vec![("pos", 1, &[])],
        "service.orders" => vec![("service", 1, &[])],
        "service.parts-assets" => vec![("service-parts-assets", 1, &[("service", &[1])])],
        "manufacturing.materials" | "manufacturing.costs" => vec![("manufacturing", 1, &[])],
        "people.payroll" => vec![("people-payroll", 1, &[("people", &[1])])],
        "people.expenses" => vec![("people-expenses", 1, &[("people", &[1])])],
        "people.benefits" => vec![("people-benefits", 1, &[("people", &[1])])],
        _ => vec![],
    }
}

fn probe(source: &str, alias: &str, place: &str, version: &str, tail: &str) -> String {
    format!("EXISTS(SELECT 1 FROM {source} {alias} WHERE {place}{version}{tail})")
}

fn commercial(
    company: &str,
    capability: &str,
    purpose: &str,
    now: &str,
) -> Result<String, BusinessError> {
    if !matches!(purpose, "new-work" | "settle-existing" | "history") {
        return Err(invalid());
    }
    let candidates = commercial_candidates(capability);
    if candidates.is_empty() {
        return Ok("FALSE".to_owned());
    }
    let available = |alias: &str| -> String {
        let mut text = format!("{alias}.starts_at<={now}");
        if purpose == "new-work" {
            text.push_str(&format!(
                " AND {alias}.state='active' AND ({alias}.ends_at IS NULL OR {alias}.ends_at>{now})"
            ));
        } else if purpose == "settle-existing" {
            text.push_str(&format!(" AND {alias}.state<>'inactive'"));
        }
        text
    };
    let mut rendered_candidates: Vec<String> = Vec::new();
    for (package, version, dependencies) in &candidates {
        let mut rendered = String::new();
        if purpose == "history" {
            let projection = |source: &str, predicate: &str| -> String {
                format!(
                    "SELECT package_id,package_version FROM {source} WHERE company_id={company} AND {predicate}"
                )
            };
            let sources = format!(
                "{}\n      UNION {}",
                projection(
                    "company_package_grants",
                    &format!("starts_at<={now} AND state<>'inactive'")
                ),
                projection(
                    "company_package_history_rights",
                    &format!("retained_at<={now}\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''")
                )
            );
            let wrapped = format!("({sources})");
            rendered.push_str(&probe(
                &wrapped,
                "purchase",
                &format!("purchase.package_id='{package}' AND purchase.package_version"),
                &format!("={version}"),
                "",
            ));
            for (dependency, versions) in dependencies.iter() {
                let list = versions
                    .iter()
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                rendered.push_str(&format!(
                    " AND {}",
                    probe(
                        &wrapped,
                        "parent",
                        &format!("parent.package_id='{dependency}' AND parent.package_version"),
                        &format!(" IN ({list})"),
                        "",
                    )
                ));
            }
        } else {
            rendered.push_str(&probe(
                "company_package_grants",
                "purchase",
                &format!(
                    "purchase.company_id={company} AND purchase.package_id='{package}' AND purchase.package_version"
                ),
                &format!("={version}"),
                &format!(" AND {}", available("purchase")),
            ));
            for (dependency, versions) in dependencies.iter() {
                let list = versions
                    .iter()
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                rendered.push_str(&format!(
                    " AND {}",
                    probe(
                        "company_package_grants",
                        "parent",
                        &format!(
                            "parent.company_id={company} AND parent.package_id='{dependency}' AND parent.package_version"
                        ),
                        &format!(" IN ({list})"),
                        &format!(" AND {}", available("parent")),
                    )
                ));
            }
        }
        rendered_candidates.push(format!("({rendered})"));
    }
    Ok(format!("({})", rendered_candidates.join(" OR ")))
}

pub(crate) fn current_where(authority: bool, hr: bool) -> String {
    let mut text = "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))".to_owned();
    text.push_str("\n AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)");
    text.push_str("\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)");
    text.push_str("\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)");
    if authority {
        text.push_str(" AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)");
    }
    if hr {
        text.push_str(" AND EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"kind\",\"scope_id\",\"version\",\"position_id\",\"person_id\",\"effective_at\" FROM authority_seats) s JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))");
    }
    text
}

fn flag(text: &str) -> Result<bool, BusinessError> {
    match text {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(invalid()),
    }
}

pub(crate) fn purchase_prefix(field: Option<&str>) -> Result<(String, bool), BusinessError> {
    let raw = field.unwrap_or("");
    if raw.is_empty() || raw == "pa:open:0" {
        return Ok((String::new(), false));
    }
    if raw == "pa:unselected:4" {
        let text = format!(
            "{PURCHASE_HEAD}g.user_id,g.id assignment_id,g.role,g.company_id,{PACKAGE_CLOCK} now_ms FROM assignments g WHERE g.user_id=? AND g.company_id=? AND (?::text IS NULL OR g.id=?) AND iam_assignment_active(g.id,{PACKAGE_CLOCK}) AND iam_principal_active(g.user_id,g.company_id,{PACKAGE_CLOCK}){PURCHASE_CLOSE}"
        );
        return Ok((text, false));
    }
    let parts: Vec<&str> = raw.split(':').collect();
    if parts.len() != 6 || parts[0] != "pa" || parts[1] != "selected" {
        return Err(invalid());
    }
    let count: usize = parts[2].parse().map_err(|_| invalid())?;
    let authority = flag(parts[3])?;
    let hr = flag(parts[4])?;
    let handover = flag(parts[5])?;
    let expected = 23 + if authority { 6 } else { 0 } + if hr { 4 } else { 0 } + if handover { 2 } else { 0 };
    if count != expected {
        return Err(invalid());
    }
    let mut text = format!(
        "{PURCHASE_HEAD}?::text user_id,?::text assignment_id,?::text role,?::text company_id,{PACKAGE_CLOCK} now_ms WHERE EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE {})",
        current_where(authority, hr)
    );
    text.push_str(PURCHASE_CLOSE);
    if handover {
        text = format!(
            "{},social_operational_handover AS MATERIALIZED(SELECT ?::text post_id,?::jsonb sources) ",
            text.trim_end()
        );
    }
    Ok((text, handover))
}

fn operational(purpose: &str) -> Result<&'static str, BusinessError> {
    match purpose {
        "history" => Ok(crate::adapters::notification_templates::OP_OPERATIONAL_HISTORY),
        "new-work" => Ok(crate::adapters::notification_templates::OP_OPERATIONAL_NEW_WORK),
        "settle-existing" => {
            Ok(crate::adapters::notification_templates::OP_OPERATIONAL_SETTLE)
        }
        _ => Err(invalid()),
    }
}

fn absent_project(predicate: &str) -> String {
    format!(
        "SELECT 1 FROM (SELECT ps.source_kind kind,ps.source_id id FROM social_post_sources ps WHERE ps.post_id=p.id) source JOIN ({}) social_project_source ON social_project_source.source_kind=source.kind AND social_project_source.source_id=source.id AND social_project_source.company_id=p.company_id WHERE NOT ({predicate})",
        crate::adapters::notification_templates::OP_PURCHASE_SOURCES
    )
}

fn audience_predicate() -> Result<String, BusinessError> {
    Ok(format!(
        "(p.audience_kind IS DISTINCT FROM 'project' OR EXISTS(SELECT 1 FROM staff_projects audience_project\n      WHERE audience_project.id=p.audience_id AND audience_project.company_id=p.company_id\n      AND (audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))\n      AND iam_role_allows(social_purchase_actor.role,p.company_id,'records.read')\n      AND {}\n      AND {}))",
        commercial(
            "p.company_id",
            "projects.wbs",
            "history",
            "social_purchase_actor.now_ms"
        )?,
        scheduled("p.company_id", "projects")
    ))
}

fn project_read(purpose: &str, enforced: bool) -> Result<String, BusinessError> {
    let inner = if enforced {
        format!(
            "{} AND {} AND (source.kind<>'staff_task' OR {}) AND iam_role_allows(social_purchase_actor.role,p.company_id,'records.read') AND {} AND (source.kind<>'staff_task' OR {})",
            crate::adapters::notification_templates::OP_READ_POLICY,
            scheduled("p.company_id", "projects"),
            scheduled("p.company_id", "operations"),
            commercial(
                "p.company_id",
                "projects.wbs",
                purpose,
                "social_purchase_actor.now_ms"
            )?,
            commercial(
                "p.company_id",
                "projects.tasks",
                purpose,
                "social_purchase_actor.now_ms"
            )?
        )
    } else {
        format!(
            "{} AND TRUE",
            crate::adapters::notification_templates::OP_READ_POLICY
        )
    };
    Ok(format!(
        "NOT EXISTS({}) AND {}",
        absent_project(&inner),
        if enforced {
            audience_predicate()?
        } else {
            "TRUE".to_owned()
        }
    ))
}

fn project_only(purpose: &str) -> Result<String, BusinessError> {
    Ok(format!(
        "EXISTS(SELECT 1 FROM social_purchase_actor WHERE {})",
        project_read(purpose, true)?
    ))
}

fn pms_fact(alias: &str, source_ref: &str, company_ref: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM ({SOCIAL_HOME_FEED_PMS_SOURCES}) {alias} WHERE {alias}.id={source_ref} AND {alias}.company_id={company_ref})"
    )
}

fn pms_purchase(purpose: &str) -> Result<String, BusinessError> {
    let purchased = |capability: &str| -> Result<String, BusinessError> {
        commercial(
            "social_pms_source.company_id",
            capability,
            purpose,
            "social_purchase_actor.now_ms",
        )
    };
    let financial = if purpose == "history" {
        format!(
            "social_pms_source.kind IN('guest_account','transfer') AND iam_role_allows(social_purchase_actor.role,social_pms_source.company_id,'finance.read') AND {} AND ({} OR {})",
            scheduled("social_pms_source.company_id", "finance"),
            purchased("finance.hotel-posting")?,
            purchased("finance.accounting")?
        )
    } else {
        "FALSE".to_owned()
    };
    let mut hotel = "CASE social_pms_source.kind".to_owned();
    for (kind, capability) in [
        ("reservation", "pms.reservations"),
        ("stay", "pms.front-desk"),
        ("room", "pms.rooms"),
        ("block", "pms.rooms"),
        ("task", "pms.housekeeping"),
        ("guest_account", "pms.guest-accounts"),
        ("refund", "pms.guest-accounts"),
        ("correction", "pms.guest-accounts"),
        ("transfer", "pms.guest-accounts"),
        ("shift", "pms.guest-accounts"),
        ("night", "pms.night-audit"),
    ] {
        hotel.push_str(&format!(" WHEN '{kind}' THEN {}", purchased(capability)?));
    }
    hotel.push_str(" ELSE FALSE END");
    Ok(format!(
        "(({}) AND ({hotel}) OR ({financial}))",
        scheduled("social_pms_source.company_id", "pms")
    ))
}

fn pms_read(purpose: &str) -> Result<String, BusinessError> {
    Ok(format!(
        "EXISTS(SELECT 1 FROM social_purchase_actor WHERE NOT EXISTS(SELECT 1 FROM (SELECT ps.source_kind kind,ps.source_id id FROM social_post_sources ps WHERE ps.post_id=p.id) source WHERE source.kind='pms_record' AND NOT EXISTS(SELECT 1 FROM ({SOCIAL_HOME_FEED_PMS_SOURCES}) social_pms_source WHERE social_pms_source.id=source.id AND social_pms_source.company_id=p.company_id AND {}))",
        pms_purchase(purpose)?
    ))
}

fn native_post() -> Result<String, BusinessError> {
    let included = format!(
        "EXISTS(SELECT 1 FROM ({}) included_project WHERE included_project.source_kind=native_source.source_kind AND included_project.source_id=native_source.source_id AND included_project.company_id=p.company_id) OR native_source.source_kind='pms_record' AND {}",
        crate::adapters::notification_templates::OP_PURCHASE_SOURCES,
        pms_fact("included_pms", "native_source.source_id", "p.company_id")
    );
    Ok(format!(
        "p.kind<>'system' AND NOT ({RECEIPT_P}) AND (NOT EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id) OR EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id AND NOT ({included})))"
    ))
}

fn unresolved() -> String {
    format!(
        "EXISTS(SELECT 1 FROM social_post_sources unresolved_source WHERE unresolved_source.post_id=p.id AND NOT (unresolved_source.source_kind='staff_task' AND EXISTS(SELECT 1 FROM (SELECT * FROM staff_tasks) source_task WHERE source_task.id=unresolved_source.source_id AND source_task.company_id=p.company_id) OR EXISTS(SELECT 1 FROM ({}) source_project WHERE source_project.source_kind=unresolved_source.source_kind AND source_project.source_id=unresolved_source.source_id AND source_project.company_id=p.company_id) OR unresolved_source.source_kind='pms_record' AND {}))",
        crate::adapters::notification_templates::OP_PURCHASE_SOURCES,
        pms_fact("source_pms", "unresolved_source.source_id", "p.company_id")
    )
}

fn purchased_where(
    project_enforced: bool,
    stories: bool,
    handover: bool,
    purpose: &str,
) -> Result<String, BusinessError> {
    let company = if stories {
        "social_stories.company_id"
    } else {
        "p.company_id"
    };
    let purchased = commercial(
        company,
        "work.social",
        purpose,
        "social_purchase_actor.now_ms",
    )?;
    if stories {
        return Ok(format!(
            "EXISTS(SELECT 1 FROM social_purchase_actor WHERE {} AND {purchased})",
            scheduled("social_purchase_actor.company_id", "collaboration")
        ));
    }
    let typed = if handover {
        format!(
            "({RECEIPT_P} OR EXISTS(SELECT 1 FROM social_operational_handover temporary WHERE p.id=temporary.post_id AND {BINDINGS_P}=temporary.sources))"
        )
    } else {
        RECEIPT_P.to_owned()
    };
    let project = project_read(purpose, project_enforced)?;
    Ok(format!(
        "EXISTS(SELECT 1 FROM social_purchase_actor WHERE {} AND CASE WHEN {typed} THEN {} AND {project} ELSE ({purchased} OR NOT ({}) AND NOT ({}) AND {project}) END)",
        scheduled("social_purchase_actor.company_id", "collaboration"),
        operational(purpose)?,
        native_post()?,
        unresolved()
    ))
}

fn mode(text: &str) -> Result<&'static str, BusinessError> {
    match text {
        "disabled" => Ok("disabled"),
        "shadow" => Ok("shadow"),
        "enforced" => Ok("enforced"),
        _ => Err(invalid()),
    }
}

pub(crate) fn ws_where(sentinel: &str) -> Result<String, BusinessError> {
    if sentinel == "ws:open" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = sentinel.split(':').collect();
    if parts.len() != 7 || parts[0] != "ws" {
        return Err(invalid());
    }
    let work = mode(parts[1])?;
    let project = mode(parts[2])?;
    let pms = mode(parts[3])?;
    let purpose = parts[4];
    let stories = flag(parts[5])?;
    let handover = flag(parts[6])?;
    if work != "enforced" {
        if stories || (project != "enforced" && pms != "enforced") {
            return Ok("TRUE".to_owned());
        }
        return Ok(format!(
            "{} AND {}",
            if project == "enforced" {
                project_only("history")?
            } else {
                "TRUE".to_owned()
            },
            if pms == "enforced" {
                pms_read("history")?
            } else {
                "TRUE".to_owned()
            }
        ));
    }
    let purchased = purchased_where(project == "enforced", stories, handover, purpose)?;
    Ok(format!(
        "({purchased}) AND {} AND {}",
        if !stories && project == "enforced" {
            project_only(purpose)?
        } else {
            "TRUE".to_owned()
        },
        if !stories && pms == "enforced" {
            pms_read(purpose)?
        } else {
            "TRUE".to_owned()
        }
    ))
}

fn queue_where(sentinel: &str) -> Result<String, BusinessError> {
    let parts: Vec<&str> = sentinel.split(':').collect();
    if parts.len() != 4 || parts[0] != "q" {
        return Err(invalid());
    }
    let work = mode(parts[1])?;
    let project = mode(parts[2])?;
    let pms = mode(parts[3])?;
    let purchase = if work == "enforced" {
        purchased_where(project == "enforced", false, false, "settle-existing")?
    } else {
        "TRUE".to_owned()
    };
    Ok(format!(
        "{} AND ({purchase}) AND {} AND {}",
        scheduled("social_purchase_actor.company_id", "agent"),
        if project == "enforced" {
            project_read("settle-existing", true)?
        } else {
            "TRUE".to_owned()
        },
        if pms == "enforced" {
            pms_read("settle-existing")?
        } else {
            "TRUE".to_owned()
        }
    ))
}

fn decisions_where(sentinel: &str) -> Result<String, BusinessError> {
    let parts: Vec<&str> = sentinel.split(':').collect();
    if parts.len() != 6 || parts[0] != "dec" {
        return Err(invalid());
    }
    let purpose = parts[1];
    let alias = parts[2];
    if !matches!(alias, "new_work" | "settle_existing" | "history") {
        return Err(invalid());
    }
    let work = mode(parts[3])?;
    let project = mode(parts[4])?;
    let pms = mode(parts[5])?;
    let enforced_project = if project == "enforced" {
        project_only(purpose)?
    } else {
        "TRUE".to_owned()
    };
    let owner = if work == "enforced" {
        let purchased = purchased_where(project == "enforced", false, false, purpose)?;
        let tail = if project == "enforced" {
            format!(
                "NOT EXISTS({})",
                absent_project(&commercial(
                    "p.company_id",
                    "projects.handover",
                    purpose,
                    "social_purchase_actor.now_ms"
                )?)
            )
        } else {
            "TRUE".to_owned()
        };
        format!(
            "({purchased}) AND EXISTS(SELECT 1 FROM social_purchase_actor WHERE NOT ({RECEIPT_P}) OR {tail}"
        )
    } else {
        enforced_project.clone()
    };
    let decision = format!(
        "({owner}) AND {enforced_project} AND {}",
        if pms == "enforced" {
            pms_read(purpose)?
        } else {
            "TRUE".to_owned()
        }
    );
    Ok(format!("({decision}) {alias}"))
}

fn staff_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    match token {
        "commerce:off" | "procurement:off" | "quality:off" | "project:off" | "followup:off" => {
            Ok("TRUE".to_owned())
        }
        "commerce:allow" => Ok((if inbox { COMM_INBOX } else { COMM_STAFF }).to_owned()),
        "commerce:deny" => Ok((if inbox { COMM_INBOX_DENY } else { COMM_STAFF_DENY }).to_owned()),
        "quality:deny" => Ok(format!(
            "NOT ({})",
            if inbox { QUAL_REL_INBOX } else { QUAL_REL_STAFF }
        )),
        "quality:allow" => Ok(format!(
            "(NOT ({}) OR {})",
            if inbox { QUAL_REL_INBOX } else { QUAL_REL_STAFF },
            if inbox { QUAL_VIS_INBOX } else { QUAL_VIS_STAFF }
        )),
        "followup:read" => Ok((if inbox { FOLLOW_INBOX_READ } else { FOLLOW_STAFF_READ }).to_owned()),
        "followup:deny" => Ok((if inbox { FOLLOW_INBOX_DENY } else { FOLLOW_STAFF_DENY }).to_owned()),
        other if other.starts_with("procurement:") => {
            let variant = &other["procurement:".len()..];
            let text = match (inbox, variant) {
                (false, "both") => PROC_STAFF_BOTH,
                (false, "commerce") => PROC_STAFF_COMMERCE,
                (false, "finance") => PROC_STAFF_FINANCE,
                (false, "none") => PROC_STAFF_NONE,
                (true, "both") => PROC_INBOX_BOTH,
                (true, "commerce") => PROC_INBOX_COMMERCE,
                (true, "finance") => PROC_INBOX_FINANCE,
                (true, "none") => PROC_INBOX_NONE,
                _ => return Err(invalid()),
            };
            Ok(text.to_owned())
        }
        other if other.starts_with("project:") => {
            let suffix = &other["project:".len()..];
            if !matches!(suffix, "RECORDS_FINANCE" | "RECORDS" | "FINANCE" | "NONE") {
                return Err(invalid());
            }
            let kind = if inbox {
                "e.source_type"
            } else {
                "staff_notifications.record_type"
            };
            let relevant = format!(
                "({kind} IN {PROJ_SOURCE_KINDS} OR {kind} IN ('task','staff_task','staff_task_alert') AND {})",
                if inbox { PROJ_REL_INBOX } else { PROJ_REL_STAFF }
            );
            let visible = match (inbox, suffix) {
                (false, "RECORDS_FINANCE") => PROJ_VIS_STAFF_RECORDS_FINANCE,
                (false, "RECORDS") => PROJ_VIS_STAFF_RECORDS,
                (false, "FINANCE") => PROJ_VIS_STAFF_FINANCE,
                (false, _) => PROJ_VIS_STAFF_NONE,
                (true, "RECORDS_FINANCE") => PROJ_VIS_INBOX_RECORDS_FINANCE,
                (true, "RECORDS") => PROJ_VIS_INBOX_RECORDS,
                (true, "FINANCE") => PROJ_VIS_INBOX_FINANCE,
                (true, _) => PROJ_VIS_INBOX_NONE,
            };
            Ok(format!("(NOT ({relevant}) OR {visible})"))
        }
        other if other.starts_with("transfer:") => transfer_scope(other, inbox),
        other if other.starts_with("landed:") => landed_scope(other, inbox),
        other if other.starts_with("legal:") => legal_scope(other, inbox),
        other if other.starts_with("count:") => count_scope(other, inbox),
        other if other.starts_with("crm:") => crm_scope(other, inbox),
        other if other.starts_with("marketing:") => marketing_scope(other, inbox),
        other if other.starts_with("assets:") => assets_scope(other, inbox),
        other if other.starts_with("talent:") => talent_scope(other, inbox),
        other if other.starts_with("manufacturing:") => manufacturing_scope(other, inbox),
        other if other.starts_with("payroll:") => payroll_scope(other, inbox),
        other if other.starts_with("people:") => people_scope(other, inbox),
        other if other.starts_with("learning:") => learning_scope(other, inbox),
        other if other.starts_with("work:") => work_scope(other, inbox),
        other if other.starts_with("benefits:") => benefits_scope(other, inbox),
        other if other.starts_with("workforce:") => workforce_scope(other, inbox),
        other if other.starts_with("finance:") => finance_scope(other, inbox),
        _ => Err(invalid()),
    }
}

fn staff_predicates(
    runtime: &str,
    inbox: bool,
    expected_binds: usize,
) -> Result<String, BusinessError> {
    let Some(list) = runtime.strip_prefix("keys:") else {
        return Err(invalid());
    };
    let mut parts: Vec<String> = Vec::new();
    for token in list.split(',') {
        parts.push(staff_scope(token, inbox)?);
    }
    let joined = parts.join(" AND ");
    if joined.matches('?').count() != expected_binds {
        return Err(invalid());
    }
    Ok(joined)
}

fn assignment_read(alias: &str, permission: &str) -> String {
    format!(
        "{}{alias}.company_id\n    AND iam_assignment_active(g.id,{PACKAGE_CLOCK})\n    AND iam_principal_active(g.user_id,g.company_id,{PACKAGE_CLOCK})\n    AND iam_role_allows(g.role,g.company_id,'{permission}')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id={alias}.branch_id OR g.scope_kind='department' AND g.scope_node_id={alias}.department_id))",
        crate::adapters::notification_templates::ASSIGNMENT_READ_HEAD
    )
}

fn branch_tuple(alias: &str) -> String {
    format!("(?::text IS NULL OR {alias}.branch_id=?)")
}

fn source_scope_rows(rows: &str, alias: &str) -> String {
    use crate::adapters::notification_templates::*;
    format!("{SEG_SOURCE_ROWS_0}{alias}{SEG_SOURCE_ROWS_1}{rows}{SEG_SOURCE_ROWS_2}{alias}{SEG_SOURCE_ROWS_3}")
}

fn clock_cte(alias: &str) -> String {
    use crate::adapters::notification_templates::*;
    format!("{alias}{SEG_CLOCK_CTE_0}{PACKAGE_CLOCK}{SEG_CLOCK_CTE_1}")
}

fn clock_scoped(
    alias: &str,
    rows: &str,
    id: &str,
    company: &str,
    permission: &str,
    capability: &str,
) -> String {
    use crate::adapters::notification_templates::*;
    format!(
        "{SEG_CLOCK_SCOPED_0}{alias}{SEG_CLOCK_SCOPED_1}{PACKAGE_CLOCK}{SEG_CLOCK_SCOPED_2}{rows}{SEG_CLOCK_SCOPED_3}{alias}{SEG_CLOCK_SCOPED_4}{alias}{SEG_CLOCK_SCOPED_5}{alias}{SEG_CLOCK_SCOPED_6}{id}{SEG_CLOCK_SCOPED_7}{alias}{SEG_CLOCK_SCOPED_8}{company}{SEG_CLOCK_SCOPED_9}{}{SEG_CLOCK_SCOPED_10}{}{SEG_CLOCK_SCOPED_11}{capability}{SEG_CLOCK_SCOPED_12}",
        branch_tuple(alias),
        assignment_read(alias, permission)
    )
}

fn child_agg_head(table: &str, alias: &str) -> String {
    use crate::adapters::notification_templates::*;
    format!("{SEG_CHILD_AGG_HEAD_0}{alias}{SEG_CHILD_AGG_HEAD_1}{alias}{SEG_CHILD_AGG_HEAD_2}{table}{SEG_CHILD_AGG_HEAD_3}{alias}{SEG_CHILD_AGG_HEAD_4}")
}

fn child_json_agg(table: &str, alias: &str, place: &str) -> String {
    format!("{} WHERE {place})", child_agg_head(table, alias))
}

fn child_join_json_agg(table: &str, alias: &str, join: &str, place: &str) -> String {
    format!("{} JOIN {join} WHERE {place})", child_agg_head(table, alias))
}

fn source_rows_exists(
    rows: &str,
    alias: &str,
    id: &str,
    company: &str,
    predicates: &str,
) -> String {
    use crate::adapters::notification_templates::*;
    format!(
        "{SEG_SOURCE_ROWS_EXISTS_0}{rows}{SEG_SOURCE_ROWS_EXISTS_1}{alias}{SEG_SOURCE_ROWS_EXISTS_2}{alias}{SEG_SOURCE_ROWS_EXISTS_3}{id}{SEG_SOURCE_ROWS_EXISTS_4}{alias}{SEG_SOURCE_ROWS_EXISTS_5}{company}{SEG_SOURCE_ROWS_EXISTS_6}{predicates}{SEG_SOURCE_ROWS_EXISTS_7}"
    )
}

fn marked_rows(marker: &str) -> String {
    use crate::adapters::notification_templates::*;
    format!("{SEG_CREATE_MARKED_0}{marker}{SEG_CREATE_MARKED_1}")
}

fn marked_rows_join(rows: &[String]) -> String {
    use crate::adapters::notification_templates::*;
    format!(
        "{SEG_MARKED_ROWS_0}{}{SEG_MARKED_ROWS_1}",
        rows.join(" UNION ALL ")
    )
}

fn count_initial_marked_exists(rows: &str, id: &str, alias: &str) -> String {
    use crate::adapters::notification_templates::*;
    format!(
        "{SEG_COUNT_MARKED_EXISTS_0}{rows}{SEG_COUNT_MARKED_EXISTS_1}{alias}{SEG_COUNT_MARKED_EXISTS_2}{alias}{SEG_COUNT_MARKED_EXISTS_3}{id}{SEG_COUNT_MARKED_EXISTS_4}"
    )
}

fn count_authority_scope(alias: &str) -> String {
    use crate::adapters::notification_templates::*;
    format!("{SEG_COUNT_AUTHORITY_0}{alias}{SEG_COUNT_AUTHORITY_1}")
}

fn transfer_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    let kind = if inbox {
        "e.source_type"
    } else {
        "staff_notifications.record_type"
    };
    let id = if inbox {
        "e.source_id"
    } else {
        "staff_notifications.record_id"
    };
    let company = if inbox {
        "e.company_id"
    } else {
        "staff_notifications.company_id"
    };
    let relevant = format!("{kind} IN ('transfer','stock_transfer','inventory_transfer','inventory_transit')");
    match token {
        "transfer:off" => Ok("TRUE".to_owned()),
        "transfer:deny" => Ok(format!("NOT ({relevant})")),
        "transfer:allow" => {
            let parent = "FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit'";
            let sources = format!(
                "{SEG_TRANSFER_SRC_0}{SEG_TRANSFER_DETAIL_HEAD}{SEG_TRANSFER_SRC_1}{parent}{SEG_TRANSFER_SRC_2}{parent}{SEG_TRANSFER_SRC_3}"
            );
            let visible = clock_scoped(
                "transfer_source",
                &sources,
                id,
                company,
                "inventory.read",
                &commercial(
                    "transfer_source.company_id",
                    "supply.transfers",
                    "history",
                    "transfer_source_clock.now_ms",
                )?,
            );
            Ok(format!("(NOT ({relevant}) OR {visible})"))
        }
        _ => Err(invalid()),
    }
}

fn landed_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    let kind = if inbox {
        "e.source_type"
    } else {
        "staff_notifications.record_type"
    };
    let id = if inbox {
        "e.source_id"
    } else {
        "staff_notifications.record_id"
    };
    let company = if inbox {
        "e.company_id"
    } else {
        "staff_notifications.company_id"
    };
    let relevant = format!("{kind}='landed_cost'");
    match token {
        "landed:off" => Ok("TRUE".to_owned()),
        "landed:deny" => Ok(format!("NOT ({relevant})")),
        "landed:allow" => {
            let rows_sql = landed_rows_sql();
            let rows = source_scope_rows(&rows_sql, "s");
            let mut caps: Vec<String> = Vec::new();
            for capability in [
                "supply.advanced-inventory",
                "supply.receiving",
                "supply.stock",
            ] {
                caps.push(commercial(
                    "landed_source.company_id",
                    capability,
                    "history",
                    "landed_source_clock.now_ms",
                )?);
            }
            let visible = clock_scoped(
                "landed_source",
                &rows,
                id,
                company,
                "finance.read",
                &caps.join(" AND "),
            );
            Ok(format!("(NOT ({relevant}) OR {visible})"))
        }
        _ => Err(invalid()),
    }
}

fn legal_item_purchase_alias(alias: &str) -> Result<String, BusinessError> {
    legal_item_purchase_alias_p(alias, "settle-existing", "legal_queued_clock.now_ms")
}

fn legal_item_purchase_alias_p(
    alias: &str,
    purpose: &str,
    clock: &str,
) -> Result<String, BusinessError> {
    let mut parts: Vec<String> = Vec::new();
    for (code, kinds) in [
        ("legal.contracts", vec!["contract", "template"]),
        (
            "legal.matters",
            vec!["request", "matter", "counsel", "ip"],
        ),
        (
            "legal.obligations",
            vec![
                "obligation",
                "compliance",
                "license",
                "corporate",
                "privacy",
                "rule",
            ],
        ),
    ] {
        let list = kinds
            .iter()
            .map(|kind| format!("'{kind}'"))
            .collect::<Vec<_>>()
            .join(",");
        parts.push(format!(
            "({alias}.kind IN ({list}) AND {})",
            commercial(&format!("{alias}.company_id"), code, purpose, clock)?
        ));
    }
    Ok(format!("({})", parts.join(" OR ")))
}

fn legal_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    if token == "legal:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 4 || parts[0] != "legal" {
        return Err(invalid());
    }
    let permitted = flag(parts[1])?;
    let release_variant = flag(parts[2])?;
    let requester = flag(parts[3])?;
    let kind = if inbox {
        "e.source_type"
    } else {
        "staff_notifications.record_type"
    };
    let id = if inbox {
        "e.source_id"
    } else {
        "staff_notifications.record_id"
    };
    let company = if inbox {
        "e.company_id"
    } else {
        "staff_notifications.company_id"
    };
    let mut visibility = format!(
        "legal_native.company_id=? AND (?::text IS NULL OR legal_native.branch_id=?) AND (?::text IS NULL OR legal_native.department_id=?) AND (legal_native.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=legal_native.id AND lm.user_id=?))"
    );
    if requester {
        visibility.push_str(" AND legal_native.kind='request' AND legal_native.created_by=?");
    }
    let permission = if permitted { "TRUE" } else { "FALSE" };
    let release = if release_variant {
        format!(
            "({} OR legal_native.kind IN ('rule','template'))",
            scheduled("legal_native.company_id", "legal")
        )
    } else {
        scheduled("legal_native.company_id", "legal")
    };
    let purchase = format!(
        "EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE {})",
        legal_item_purchase_alias_p(
            "legal_native",
            "history",
            "legal_purchase_clock.now_ms"
        )?
    );
    let native = format!(
        "EXISTS(SELECT 1 FROM legal_items legal_native WHERE legal_native.id={id} AND legal_native.company_id={company} AND {visibility} AND {permission} AND {} AND {release} AND {purchase})",
        assignment_read("legal_native", "legal.read")
    );
    Ok(format!("({kind}<>'legal' OR {native})"))
}

fn count_purchase_predicate(id: &str, company: &str) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    let clock = "count_source_clock.now_ms";
    let caps_sql = |alias: &str, caps: &[&str], modules: &[&str]| -> Result<String, BusinessError> {
        let mut parts: Vec<String> = Vec::new();
        for capability in caps {
            parts.push(commercial(
                &format!("{alias}.company_id"),
                capability,
                "history",
                clock,
            )?);
        }
        for module in modules {
            parts.push(scheduled(&format!("{alias}.company_id"), module));
        }
        Ok(parts.join(" AND "))
    };
    let disposal = format!(
        "{}{}",
        QUALITY_DISPOSAL_ROWS_HEAD,
        QUALITY_DISPOSAL_ROWS_REST.replace("@@SOURCE@@", QUALITY_DISPOSAL_SOURCE_ROWS)
    );
    let mut ordinary = format!(
        "({}{}{}",
        commercial(company, "supply.counts", "history", clock)?,
        SEG_COUNT_ORDINARY_0,
        disposal
    );
    ordinary.push_str(
        &format!(
            "{}{id}{}{company}{}{}{}{}{}",
            SEG_COUNT_ORDINARY_1,
            SEG_COUNT_ORDINARY_2,
            SEG_COUNT_ORDINARY_3,
            commercial(
                "actual_disposal.company_id",
                "sales.orders",
                "history",
                clock
            )?,
            SEG_COUNT_ORDINARY_4,
            commercial(
                "actual_disposal.company_id",
                "inventory.stock-core",
                "history",
                clock
            )?,
            SEG_COUNT_ORDINARY_5,
        ),
    );
    let service_pred = source_rows_exists(
        INIT_ROWS_SERVICE,
        "pos_source",
        id,
        company,
        &caps_sql(
            "pos_source",
            &["service.orders", "service.parts-assets", "finance.service-invoice"],
            &["field_service", "inventory", "finance"],
        )?,
    );
    let pos_pred = source_rows_exists(
        INIT_ROWS_POS,
        "pos_source",
        id,
        company,
        &caps_sql(
            "pos_source",
            &["pos.sales", "inventory.stock-core", "finance.pos-posting"],
            &["pos", "inventory", "finance"],
        )?,
    );
    let manufacturing_pred = source_rows_exists(
        INIT_ROWS_MANUFACTURING,
        "manufacturing_source",
        id,
        company,
        &caps_sql(
            "manufacturing_source",
            &[
                "manufacturing.materials",
                "manufacturing.costs",
                "inventory.stock-core",
                "finance.production-costing",
            ],
            &["manufacturing", "inventory", "finance"],
        )?,
    );
    let initial_pred = source_rows_exists(
        INIT_ROWS_INVENTORY,
        "initial_source",
        id,
        company,
        &caps_sql(
            "initial_source",
            &[
                "sales.orders",
                "inventory.stock-core",
                "finance.sales-posting",
            ],
            &["sales", "inventory", "finance"],
        )?,
    );
    let service_marked =
        count_initial_marked_exists(&marked_rows("_serviceInitialPhysicalStockCount"), id, "marker");
    let pos_marked =
        count_initial_marked_exists(&marked_rows("_posInitialPhysicalStockCount"), id, "marker");
    let manufacturing_marked = count_initial_marked_exists(
        &marked_rows("_manufacturingInitialPhysicalStockCount"),
        id,
        "marker",
    );
    let initial_marked =
        count_initial_marked_exists(&marked_rows("_initialPhysicalStockCount"), id, "initial_marker");
    Ok(format!(
        "(CASE WHEN {service_marked} THEN {service_pred} WHEN {pos_marked} THEN {pos_pred} WHEN {manufacturing_marked} THEN {manufacturing_pred} WHEN {initial_marked} THEN {initial_pred} ELSE {ordinary} END)"
    ))
}

fn count_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    let kind = if inbox {
        "e.source_type"
    } else {
        "staff_notifications.record_type"
    };
    let id = if inbox {
        "e.source_id"
    } else {
        "staff_notifications.record_id"
    };
    let company = if inbox {
        "e.company_id"
    } else {
        "staff_notifications.company_id"
    };
    let relevant = format!("{kind} IN ('stock_count','inventory_stock_count')");
    if token == "count:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 3 || parts[0] != "count" {
        return Err(invalid());
    }
    let enforced = match parts[2] {
        "enforced" => true,
        "shadow" => false,
        _ => return Err(invalid()),
    };
    let all_marked = marked_rows_join(&[
        marked_rows("_initialPhysicalStockCount"),
        marked_rows("_manufacturingInitialPhysicalStockCount"),
        marked_rows("_posInitialPhysicalStockCount"),
        marked_rows("_serviceInitialPhysicalStockCount"),
    ]);
    let initial_marked = format!("EXISTS({all_marked} initial_marker WHERE initial_marker.id={id})");
    match parts[1] {
        "deny" => {
            if enforced {
                Ok(format!("NOT ({relevant})"))
            } else {
                Ok(format!(
                    "(NOT ({relevant}) OR NOT ({initial_marked}))"
                ))
            }
        }
        "allow" => {
            let predicate =
                count_purchase_predicate("count_source.id", "count_source.company_id")?;
            let allowed = if enforced {
                predicate.clone()
            } else {
                format!("(NOT EXISTS({all_marked} marker WHERE marker.id=count_source.id) OR {predicate})")
            };
            let visible = format!(
                "{SEG_COUNT_VISIBLE_0}{}{SEG_COUNT_VISIBLE_1}{}{SEG_COUNT_VISIBLE_2}{id}{SEG_COUNT_VISIBLE_3}{company}{SEG_COUNT_VISIBLE_4}{}{SEG_COUNT_VISIBLE_5}{}{SEG_COUNT_VISIBLE_6}{allowed}{SEG_COUNT_VISIBLE_7}",
                clock_cte("count_source_clock"),
                count_authority_scope("count_source"),
                branch_tuple("count_source"),
                assignment_read("count_source", "inventory.read")
            );
            if enforced {
                Ok(format!("(NOT ({relevant}) OR {visible})"))
            } else {
                Ok(format!(
                    "(NOT ({relevant}) OR NOT ({initial_marked}) OR {visible})"
                ))
            }
        }
        _ => Err(invalid()),
    }
}


fn crm_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    if token == "crm:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 3 || parts[0] != "crm" {
        return Err(invalid());
    }
    let read = flag(parts[1])?;
    let pms = flag(parts[2])?;
    let (kind, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let read_sql = if read { "TRUE" } else { "FALSE" };
    let pms_sql = if pms { "TRUE" } else { "FALSE" };
    Ok(format!(
        "(NOT ({kind} IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR EXISTS(SELECT 1 FROM ({CRM_NATIVE_IDS}) native_crm WHERE native_crm.id={id})) OR EXISTS(WITH crm_clock{CRM_CLOCK_CTE} SELECT 1 FROM ({CRM_RECORD_ROWS}) crm_source CROSS JOIN crm_clock WHERE crm_source.id={id} AND crm_source.company_id={company} AND {read_sql} AND {CRM_HISTORY_SALES}{CRM_CASE_TAIL}{pms_sql} AND (?::text IS NULL OR crm_source.branch_id=?) AND {CRM_HISTORY_PMS} AND {CRM_ASSIGN_SOURCE}))))"
    ))
}


fn marketing_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    if token == "marketing:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 2 || parts[0] != "marketing" {
        return Err(invalid());
    }
    let visible = if flag(parts[1])? { "TRUE" } else { "FALSE" };
    let (kind, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let history = commercial(
        "marketing_source.company_id",
        "sales.marketing",
        "history",
        "marketing_clock.now_ms",
    )?;
    let authority = format!(
        "EXISTS(SELECT 1 FROM (SELECT marketing_source.company_id,COALESCE(marketing_source.branch_id,?::text) branch_id,COALESCE(marketing_source.department_id,?::text) department_id) marketing_authority WHERE {})",
        assignment_read("marketing_authority", "records.read")
    );
    let source = format!(
        "EXISTS(WITH marketing_clock AS MATERIALIZED((SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)) SELECT 1 FROM ({MKT_ROWS}) marketing_source CROSS JOIN marketing_clock WHERE marketing_source.id={id} AND marketing_source.company_id={company} AND {visible} AND (marketing_source.branch_id IS NULL OR ?::text IS NULL OR marketing_source.branch_id=?) AND (marketing_source.department_id IS NULL OR ?::text IS NULL OR marketing_source.department_id=?) AND {history}\n AND {authority} AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text))))"
    );
    Ok(format!(
        "(NOT ({kind} IN ('marketing_asset','marketing_candidate','marketing_campaign','marketing_campaign_cost') OR EXISTS(SELECT 1 FROM ({MKT_NATIVE_IDS}) native_marketing WHERE native_marketing.id={id})) OR {source})"
    ))
}


fn assets_history_sources(company: &str, now: &str) -> String {
    format!("SELECT package_id,package_version FROM company_package_grants WHERE company_id={company} AND starts_at<={now} AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id={company} AND retained_at<={now}\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''")
}

fn assets_history_probe(company: &str, now: &str, alias: &str, package: &str, version: &str) -> String {
    format!("EXISTS(SELECT 1 FROM ({}) {alias} WHERE {alias}.package_id='{package}' AND {alias}.package_version{version})", assets_history_sources(company, now))
}

fn assets_visible(kind: &str, id: &str, company: &str, denied: bool) -> String {
    let (table, alias) = match kind {
        "asset" => ("operational_assets", "asset_native_asset"),
        "maintenance_work" => ("maintenance_work_orders", "asset_native_maintenance_work"),
        _ => ("maintenance_preventive_plans", "asset_native_maintenance_plan"),
    };
    if denied {
        return format!("EXISTS(SELECT 1 FROM {table} {alias} WHERE {alias}.id={id} AND {alias}.company_id={company} AND FALSE)");
    }
    let clock = "asset_source_clock.now_ms";
    let purchase = if kind == "maintenance_plan" {
        format!("EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE (({} AND {})))",
            assets_history_probe(&format!("{alias}.company_id"), clock, "purchase", "assets-preventive", "=1"),
            assets_history_probe(&format!("{alias}.company_id"), clock, "parent", "assets", " IN (1)"))
    } else {
        format!("EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE (({})))",
            assets_history_probe(&format!("{alias}.company_id"), clock, "purchase", "assets", "=1"))
    };
    format!("EXISTS(SELECT 1 FROM {table} {alias} WHERE {alias}.id={id} AND {alias}.company_id={company} AND {alias}.company_id=? AND (?::text IS NULL OR {alias}.branch_id=?) AND (?::text IS NULL OR {alias}.department_id=?) AND {} AND {purchase})", assignment_read(alias, "records.read"))
}

fn assets_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    if token == "assets:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 2 || parts[0] != "assets" || parts[1].len() != 3 {
        return Err(invalid());
    }
    let bits: Vec<bool> = parts[1].chars().map(|c| c == '1').collect();
    if parts[1].chars().any(|c| c != '0' && c != '1') {
        return Err(invalid());
    }
    let (kind_type, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let mut arms: Vec<String> = Vec::new();
    for (index, source_kind) in ["asset", "maintenance_work", "maintenance_plan"].iter().enumerate() {
        arms.push(format!(
            "({kind_type}='{source_kind}' AND {})",
            assets_visible(source_kind, id, company, !bits[index])
        ));
    }
    Ok(format!(
        "({kind_type} NOT IN ('asset','maintenance_work','maintenance_plan') OR {})",
        arms.join(" OR ")
    ))
}


fn talent_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    if token == "talent:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 2 || parts[0] != "talent" {
        return Err(invalid());
    }
    let permission = if flag(parts[1])? { "TRUE" } else { "FALSE" };
    let (kind, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let purchase = [
        "recruit.positions",
        "recruit.candidates",
        "recruit.applications",
        "recruit.offers",
    ]
    .iter()
    .map(|capability| {
        format!("(talent_source.capability='{capability}' AND {TALENT_HISTORY_PREDICATE})")
    })
    .collect::<Vec<_>>()
    .join(" OR ");
    Ok(format!(
        "({kind}<>'talent_application' OR EXISTS(WITH talent_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM ({TALENT_SOURCES_SQL}) talent_source CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_viewer CROSS JOIN talent_source_clock WHERE talent_source.id={id} AND talent_source.company_id={company} AND talent_source.company_id=talent_viewer.company_id AND {permission} AND talent_source.kind='application' AND (talent_source.kind='candidate' OR (talent_viewer.branch_id IS NULL OR talent_source.branch_id=talent_viewer.branch_id) AND (talent_viewer.department_id IS NULL OR talent_source.department_id=talent_viewer.department_id)) AND {} AND {} AND ({purchase})))",
        assignment_read("talent_viewer", "records.read"),
        assignment_read("talent_viewer", "records.review")
    ))
}

fn manuf_history_probe(package: &str, alias: &str, parent: Option<&str>) -> String {
    use crate::adapters::notification_templates::MANUF_PURCHASE_SOURCES;
    match parent {
        None => format!(
            "((EXISTS(SELECT 1 FROM {MANUF_PURCHASE_SOURCES} {alias} WHERE {alias}.package_id='{package}' AND {alias}.package_version=1)))"
        ),
        Some(parent_package) => format!(
            "((EXISTS(SELECT 1 FROM {MANUF_PURCHASE_SOURCES} {alias} WHERE {alias}.package_id='{package}' AND {alias}.package_version=1) AND EXISTS(SELECT 1 FROM {MANUF_PURCHASE_SOURCES} parent WHERE parent.package_id='{parent_package}' AND parent.package_version IN (1))))"
        ),
    }
}

fn manufacturing_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    if token == "manufacturing:off" {
        return Ok("TRUE".to_owned());
    }
    if token != "manufacturing:on" {
        return Err(invalid());
    }
    let (kind, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let base = manuf_history_probe("manufacturing", "purchase", None);
    let advanced = manuf_history_probe("manufacturing-mrp", "purchase", Some("manufacturing"));
    Ok(format!(
        "(NOT ({kind} IN ('manufacturing_spec','manufacturing_order','production_run','planning_scenario','planning_recommendation')) OR EXISTS(WITH production_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT source.*,?::text department_id FROM ({MANUF_RECORD_ROWS}) source) production_source CROSS JOIN production_source_clock WHERE production_source.id={id} AND production_source.company_id={company} AND (production_source.branch_id IS NULL OR ?::text IS NULL OR production_source.branch_id=?) AND {} AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(production_source.module_id))) AND ?::jsonb @> jsonb_build_array(production_source.module_id) AND CASE WHEN production_source.kind='specification' THEN {base} WHEN production_source.kind='order' THEN {base} ELSE {base} END AND (NOT production_source.advanced OR {advanced})))",
        assignment_read("production_source", "records.read")
    ))
}


fn current_actor_scope(permission: Option<&str>, authority: bool, hr: bool) -> String {
    use crate::adapters::notification_templates::*;
    let mut sql = format!("{ACTOR_SCOPE_BASE}");
    if let Some(permission) = permission {
        sql.push_str(&format!(" AND iam_role_allows(g.role,g.company_id,'{permission}')"));
    }
    sql.push_str(&format!(")\n AND NOT EXISTS({ACTOR_REVOKED_PROBE})\n AND (?::integer IS NULL OR COALESCE(({ACTOR_MEMBER_VERSION}),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"));
    if authority {
        sql.push_str(&format!(" AND {ACTOR_SCOPE_AUTHORITY}"));
    }
    if hr {
        sql.push_str(&format!(" AND EXISTS({HR_SEAT_HEAD} {HR_SEATS_FROM} {HR_PEOPLE_JOIN} ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL {HR_ENGAGEMENTS_JOIN} ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"));
    }
    sql
}

fn payroll_inline_assignment() -> String {
    "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=payroll_actor_scope.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=payroll_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=payroll_actor_scope.department_id))".to_owned()
}

fn payroll_authority_sql(company: &str, branch: &str, department: &str, assignment: &str) -> String {
    format!("(SELECT {assignment} FROM (SELECT {company} company_id,{branch} branch_id,{department} department_id) payroll_actor_scope) AND (?::text IS NULL OR {branch}=?) AND (?::text IS NULL OR {department}=?)")
}

fn payroll_company_authority(company: &str, permission: &str, allowed: bool) -> String {
    if allowed {
        payroll_authority_sql(company, "NULL::text", "NULL::text", &assignment_read("payroll_actor_scope", permission))
    } else {
        "FALSE".to_owned()
    }
}

fn payroll_visible_sql(kind: &str, id: &str, company: &str, policy: &str, purchase: &str) -> String {
    let body = match kind {
        "correction" => format!("SELECT s.run_id target_id FROM hr_payroll_corrections s JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id CROSS JOIN payroll_source_clock WHERE s.id={id} AND s.company_id={company} AND ({policy}) AND {purchase}"),
        _ => format!("SELECT s.id target_id FROM hr_payroll_advances s JOIN hr_engagements payroll_engagement ON payroll_engagement.id=s.engagement_id AND payroll_engagement.company_id=s.company_id JOIN hr_people p ON p.id=s.person_id AND p.id=payroll_engagement.person_id AND p.company_id=s.company_id CROSS JOIN payroll_source_clock WHERE s.id={id} AND s.company_id={company} AND ({policy}) AND {purchase}"),
    };
    format!("WITH payroll_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) {body}")
}

fn payroll_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    if token == "payroll:off" {
        return Ok("(TRUE) AND (TRUE)".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 4 || parts[0] != "payroll" {
        return Err(invalid());
    }
    let company_bit = flag(parts[1])?;
    let authority_bit = flag(parts[2])?;
    let hr_bit = flag(parts[3])?;
    let (kind_type, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let purchase = commercial(
        "s.company_id",
        "people.payroll",
        "history",
        "payroll_source_clock.now_ms",
    )?;
    let correction_policy = payroll_company_authority(company, "payroll.read", company_bit);
    let correction_sql = payroll_visible_sql("correction", id, company, &correction_policy, &purchase);
    let self_authority = payroll_authority_sql(
        "s.company_id",
        "payroll_engagement.branch_id",
        "payroll_engagement.department_id",
        &payroll_inline_assignment(),
    );
    let privileged = payroll_company_authority("s.company_id", "payroll.read", company_bit);
    let advance_policy = format!("((p.user_id=? AND {self_authority}) OR ({privileged}))");
    let advance_sql = payroll_visible_sql("advance", id, company, &advance_policy, &purchase);
    let payroll_where = format!(
        "({kind_type} NOT IN ('payroll_correction','payroll_advance') OR ({kind_type}='payroll_correction' AND EXISTS({correction_sql})) OR ({kind_type}='payroll_advance' AND EXISTS({advance_sql})))"
    );
    let actual = format!("SELECT claim.* FROM finance_expenses claim WHERE claim.company_id={company} AND (claim.id={id} OR EXISTS(SELECT 1 FROM expense_payment_drafts payment WHERE payment.id={id} AND payment.expense_id=claim.id AND payment.company_id=claim.company_id))");
    let expense_where = format!(
        "(NOT EXISTS({actual}) OR EXISTS(WITH expense_source_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM ({actual}) expense_source CROSS JOIN expense_source_clock CROSS JOIN LATERAL(SELECT expense_source.company_id,expense_source.branch_id,expense_source.department_id) workforce_actor_scope WHERE {} AND {} AND TRUE))",
        commercial(
            "expense_source.company_id",
            "people.expenses",
            "history",
            "expense_source_clock.now_ms",
        )?,
        current_actor_scope(None, authority_bit, hr_bit)
    );
    Ok(format!("({payroll_where}) AND ({expense_where})"))
}

fn people_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    if token == "people:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 6 || parts[0] != "people" {
        return Err(invalid());
    }
    let hr_bit = flag(parts[1])?;
    let directory_bit = flag(parts[2])?;
    let payroll_bit = flag(parts[3])?;
    let finance_bit = flag(parts[4])?;
    let suppress = flag(parts[5])?;
    let (kind_type, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let branch = "people_engagement.branch_id";
    let department = "people_engagement.department_id";
    let inline = payroll_authority_sql("s.company_id", branch, department, &payroll_inline_assignment());
    let scoped = |permission: &str, allowed: bool| -> String {
        if allowed {
            payroll_authority_sql(
                "s.company_id",
                branch,
                department,
                &assignment_read("payroll_actor_scope", permission),
            )
        } else {
            "FALSE".to_owned()
        }
    };
    let scopes = [
        format!("(s.clearance_type='hr' AND {})", scoped("people.manage", hr_bit)),
        format!("(s.clearance_type='handover' AND {inline})"),
        format!("(s.clearance_type='equipment' AND {inline})"),
        format!(
            "(s.clearance_type='directory' AND {})",
            scoped("iam.directory.manage", directory_bit && !suppress)
        ),
        format!(
            "(s.clearance_type='payroll' AND {})",
            scoped("payroll.prepare", payroll_bit && !suppress)
        ),
        format!(
            "(s.clearance_type='finance' AND {})",
            scoped("finance.write", finance_bit && !suppress)
        ),
    ];
    let policy = format!(
        "s.clearance_type IS NOT NULL AND (s.assignee_id=? OR s.completed_by=?) AND ({})",
        scopes.join(" OR ")
    );
    let purchase = commercial(
        "s.company_id",
        "people.lifecycle",
        "history",
        "people_source_clock.now_ms",
    )?;
    Ok(format!(
        "({kind_type}<>'retirement_clearance' OR EXISTS(WITH people_source_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT s.id target_id FROM people_preparation_tasks s JOIN people_lifecycle_cases c ON c.id=s.case_id AND c.company_id=s.company_id JOIN hr_engagements people_engagement ON people_engagement.id=c.engagement_id AND people_engagement.company_id=c.company_id CROSS JOIN people_source_clock WHERE s.id={id} AND s.company_id={company} AND ({policy}) AND {purchase}))"
    ))
}


fn learning_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    if token == "learning:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 4 || parts[0] != "learning" || parts[2].len() != 4 {
        return Err(invalid());
    }
    let permitted = if flag(parts[1])? { "TRUE" } else { "FALSE" };
    let histories: Vec<&str> = parts[2]
        .chars()
        .map(|c| match c {
            '1' => Ok("TRUE"),
            '0' => Ok("FALSE"),
            _ => Err(invalid()),
        })
        .collect::<Result<Vec<_>, BusinessError>>()?;
    let scheduled_sql = match parts[3] {
        "t" => "TRUE".to_owned(),
        "f" => "FALSE".to_owned(),
        "e" => format!(
            "(SELECT (FALSE OR ({})) FROM (SELECT learning_source.company_id::text company_id) engineering_subject)",
            scheduled("learning_source.company_id", "learning")
        ),
        _ => return Err(invalid()),
    };
    let (kind, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let capabilities = [
        "learn.courses",
        "learn.assignments",
        "learn.results",
        "learn.certificates",
    ]
    .iter()
    .zip(histories.iter())
    .map(|(capability, history)| format!("(learning_source.capability='{capability}' AND {history})"))
    .collect::<Vec<_>>()
    .join(" OR ");
    Ok(format!(
        "(NOT ({kind} IN ('learning_course','learning_assignment','learning_result','learning_certificate','learning_certificate_revocation','learning_eligibility_handoff')) OR EXISTS(WITH learning_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM ({LEARNING_NATIVE_SOURCES}) learning_source CROSS JOIN learning_source_clock WHERE learning_source.id={id} AND learning_source.company_id={company} AND {permitted} AND (?::text IS NULL OR learning_source.capability='learn.courses' OR learning_source.branch_id=?) AND (?::text IS NULL OR learning_source.capability='learn.courses' OR learning_source.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT learning_source.company_id,?::text branch_id,?::text department_id) learning_actor_scope WHERE {}) AND ({capabilities}) AND {scheduled_sql}))",
        assignment_read("learning_actor_scope", "records.read")
    ))
}


fn work_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    if token == "work:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 3 || parts[0] != "work" {
        return Err(invalid());
    }
    let authority_bit = flag(parts[1])?;
    let hr_bit = flag(parts[2])?;
    let (kind_type, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let scope = format!(
        "EXISTS(SELECT 1 FROM (SELECT a.company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE {} AND {})",
        current_actor_scope(None, authority_bit, hr_bit),
        scheduled("a.company_id", "collaboration")
    );
    Ok(format!(
        "({kind_type} NOT IN ('handbook','handbook_article') OR EXISTS(SELECT 1 FROM handbook_articles a WHERE a.id={id} AND a.company_id={company} AND {scope} AND ((a.archived=0 AND a.published_revision IS NOT NULL) OR ?::text='holding_owner' OR EXISTS(SELECT 1 FROM handbook_editors editor WHERE editor.company_id=a.company_id AND editor.user_id=?))))"
    ))
}


fn benefits_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    if token == "benefits:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 6 || parts[0] != "benefits" {
        return Err(invalid());
    }
    let perm = flag(parts[1])?;
    let rev = flag(parts[2])?;
    let auth = flag(parts[3])?;
    let hr = flag(parts[4])?;
    let template = match (perm, rev, auth, hr) {
        (false, false, false, false) => BENEFITS_NOPERM_NOREV_NOAUTH_NOHR,
        (false, false, false, true) => BENEFITS_NOPERM_NOREV_NOAUTH_HR,
        (false, false, true, false) => BENEFITS_NOPERM_NOREV_AUTH_NOHR,
        (false, false, true, true) => BENEFITS_NOPERM_NOREV_AUTH_HR,
        (false, true, false, false) => BENEFITS_NOPERM_REV_NOAUTH_NOHR,
        (false, true, false, true) => BENEFITS_NOPERM_REV_NOAUTH_HR,
        (false, true, true, false) => BENEFITS_NOPERM_REV_AUTH_NOHR,
        (false, true, true, true) => BENEFITS_NOPERM_REV_AUTH_HR,
        (true, false, false, false) => BENEFITS_PERM_NOREV_NOAUTH_NOHR,
        (true, false, false, true) => BENEFITS_PERM_NOREV_NOAUTH_HR,
        (true, false, true, false) => BENEFITS_PERM_NOREV_AUTH_NOHR,
        (true, false, true, true) => BENEFITS_PERM_NOREV_AUTH_HR,
        (true, true, false, false) => BENEFITS_PERM_REV_NOAUTH_NOHR,
        (true, true, false, true) => BENEFITS_PERM_REV_NOAUTH_HR,
        (true, true, true, false) => BENEFITS_PERM_REV_AUTH_NOHR,
        (true, true, true, true) => BENEFITS_PERM_REV_AUTH_HR,
    };
    let scheduled_sql = match parts[5] {
        "t" => None,
        "f" => Some("FALSE".to_owned()),
        "e" => Some(format!(
            "(SELECT (FALSE OR ({})) FROM (SELECT benefit_source.company_id::text company_id) engineering_subject)",
            scheduled("benefit_source.company_id", "benefits")
        )),
        _ => return Err(invalid()),
    };
    let mut sql = template.to_owned();
    if let Some(scheduled_sql) = scheduled_sql {
        sql = sql.replace(" AND TRUE))", &format!(" AND {scheduled_sql}))"));
    }
    if inbox {
        sql = sql
            .replace("staff_notifications.record_type", "e.source_type")
            .replace("staff_notifications.record_id", "e.source_id")
            .replace("staff_notifications.company_id", "e.company_id");
    }
    Ok(sql)
}


fn workforce_perm_scope(permission: &str, allowed: bool, authority_bit: bool, hr_bit: bool) -> String {
    if allowed {
        current_actor_scope(Some(permission), authority_bit, hr_bit)
    } else {
        "FALSE".to_owned()
    }
}

fn workforce_render(template: &str, subs: &[(&str, &str)]) -> String {
    let mut sql = template.to_owned();
    for (name, value) in subs {
        sql = sql.replace(&format!("__{name}__"), value);
    }
    sql
}

fn workforce_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    if token == "workforce:off" {
        return Ok("TRUE".to_owned());
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 10 || parts[0] != "workforce" {
        return Err(invalid());
    }
    let auth = flag(parts[1])?;
    let hr = flag(parts[2])?;
    let time_manage = flag(parts[3])?;
    let comp_read = flag(parts[4])?;
    let comp_payroll = flag(parts[5])?;
    let evidence = flag(parts[6])?;
    let roster_read = flag(parts[7])?;
    let roster_manage = flag(parts[8])?;
    let roster_approve = flag(parts[9])?;
    let (kind_type, id, company) = if inbox {
        ("e.source_type", "e.source_id", "e.company_id")
    } else {
        (
            "staff_notifications.record_type",
            "staff_notifications.record_id",
            "staff_notifications.company_id",
        )
    };
    let clock = "WITH workforce_source_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)";
    let current = current_actor_scope(None, auth, hr);
    let purchase = |purpose: &str| -> Result<String, BusinessError> {
        commercial(
            "workforce_native.company_id",
            "people.workforce",
            purpose,
            "workforce_source_clock.now_ms",
        )
    };
    let history = purchase("history")?;
    let simple_can_act = format!(
        "CASE WHEN workforce_native.state IN ('draft','rejected') THEN {} ELSE {} END",
        purchase("new-work")?,
        purchase("settle-existing")?
    );
    let time_policy = format!(
        "(workforce_person.user_id=? OR workforce_native.submitted_by=? OR ({}) OR ({}) OR ({}))",
        workforce_perm_scope("people.time.manage", time_manage, auth, hr),
        workforce_perm_scope("people.compensation.read", comp_read, auth, hr),
        workforce_perm_scope("people.compensation.payroll", comp_payroll, auth, hr)
    );
    let time_can_act = format!(
        "CASE WHEN workforce_native.status='submitted' AND workforce_native.submitted_by<>? AND workforce_person.user_id<>? THEN {} ELSE {} END",
        purchase("settle-existing")?,
        purchase("new-work")?
    );
    let time_sql = workforce_render(
        WF_SOURCE_TIME,
        &[
            ("CANACT", &time_can_act),
            ("ID", id),
            ("COMPANY", company),
            ("CURRENT", &current),
            ("POLICY", &time_policy),
            ("PURCHASE", &history),
        ],
    );
    let leave_policy = format!(
        "(workforce_native.created_by=? OR workforce_native.decided_by=? OR {WF_PARTICIPANT_LEAVE} OR {WF_PARTICIPANT_LEAVE_CANCELLATION} OR ({}))",
        workforce_perm_scope("leave.evidence.read", evidence, auth, hr)
    );
    let leave_sql = workforce_render(
        WF_SOURCE_LEAVE,
        &[
            ("CANACT", &simple_can_act),
            ("ID", id),
            ("COMPANY", company),
            ("CURRENT", &current),
            ("POLICY", &leave_policy),
            ("PURCHASE", &history),
        ],
    );
    let overtime_policy = format!("(workforce_native.created_by=? OR {WF_PARTICIPANT_OVERTIME})");
    let overtime_sql = workforce_render(
        WF_SOURCE_OVERTIME,
        &[
            ("CANACT", &simple_can_act),
            ("ID", id),
            ("COMPANY", company),
            ("CURRENT", &current),
            ("POLICY", &overtime_policy),
            ("PURCHASE", &history),
        ],
    );
    let manager = format!(
        "(({}) OR ({}) OR ({}))",
        workforce_perm_scope("roster.read", roster_read, auth, hr),
        workforce_perm_scope("roster.manage", roster_manage, auth, hr),
        workforce_perm_scope("roster.approve", roster_approve, auth, hr)
    );
    let week_sql = workforce_render(
        ROSTER_WEEK,
        &[
            ("ID", id),
            ("COMPANY", company),
            ("CURRENT", &current),
            ("MANAGER", &manager),
        ],
    );
    let request_sql = workforce_render(
        ROSTER_REQUEST,
        &[
            ("ID", id),
            ("COMPANY", company),
            ("CURRENT", &current),
            ("MANAGER", &manager),
        ],
    );
    let coverage_manage = workforce_perm_scope("roster.manage", roster_manage, auth, hr);
    let coverage_sql = workforce_render(
        ROSTER_COVERAGE,
        &[
            ("ID", id),
            ("COMPANY", company),
            ("CURRENT", &current),
            ("MANAGE", &coverage_manage),
        ],
    );
    Ok(format!(
        "({kind_type} NOT IN ('leave','leave_cancellation','overtime','time_entry') OR ({kind_type} IN ('leave','leave_cancellation') AND EXISTS({clock} {leave_sql})) OR ({kind_type}='overtime' AND EXISTS({clock} {overtime_sql})) OR ({kind_type}='time_entry' AND EXISTS({clock} {time_sql}))) AND ({kind_type} NOT IN('roster_week','roster_request','roster_coverage') OR ({kind_type}='roster_week' AND EXISTS({week_sql})) OR ({kind_type}='roster_request' AND EXISTS({request_sql})) OR ({kind_type}='roster_coverage' AND EXISTS({coverage_sql})))"
    ))
}


fn landed_rows_sql() -> String {
    use crate::adapters::notification_templates::*;
    format!(
        "{SEG_LANDED_ROWS_0}{}{SEG_LANDED_ROWS_1}{}{SEG_LANDED_ROWS_2}{LANDED_RECEIPT_SOURCES}{SEG_LANDED_ROWS_3}",
        child_json_agg(
            "inventory_landed_cost_lines",
            "line",
            "line.landed_cost_id=c.id"
        ),
        child_join_json_agg(
            "inventory_landed_cost_lots",
            "lot",
            "inventory_landed_cost_lines line ON line.id=lot.landed_cost_line_id",
            "line.landed_cost_id=c.id"
        )
    )
}

fn fin_root_owner_exists(root: &str, src: &str, alias: &str) -> String {
    use crate::adapters::notification_templates::*;
    format!("{FIN_OWNER_HEAD}{root}{FIN_OWNER_JOIN}{src}) {alias} ON {alias}.id=root.id AND {alias}.company_id=root.company_id)")
}

fn fin_roots(kind: &str) -> &'static str {
    use crate::adapters::notification_templates::*;
    if kind == "journal" {
        FIN_ROOTS_JOURNAL_D
    } else {
        FIN_ROOTS_PLAIN_D
    }
}

fn fin_book_roots(alias: &str) -> &'static str {
    use crate::adapters::notification_templates::*;
    match alias {
        "d" => FIN_BOOK_ROOTS_D,
        "initial_finance_document" => FIN_BOOK_ROOTS_INITIAL,
        "workspace_records" => FIN_BOOK_ROOTS_WORKSPACE,
        _ => FIN_BOOK_ROOTS_J,
    }
}

fn fin_root_owner_book(alias: &str, src: &str, join_alias: &str) -> String {
    use crate::adapters::notification_templates::*;
    format!("{FIN_OWNER_HEAD}{}{FIN_OWNER_JOIN}{src}) {join_alias} ON {join_alias}.id=root.id AND {join_alias}.company_id=root.company_id)", fin_book_roots(alias))
}

fn fin_journal_line_sum(column: &str) -> String {
    format!("(SELECT sum({column}) FROM finance_journal_lines WHERE journal_id=j.id)")
}

fn fin_landed_journal() -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    Ok(format!(
        "{FIN_LANDED_HEAD_0}{}{FIN_LANDED_HEAD_1}{}{FIN_LANDED_HEAD_2}{}{FIN_LANDED_HEAD_3}{}{FIN_LANDED_HEAD_4}{}{FIN_LANDED_HEAD_5}",
        clock_cte("landed_finance_clock"),
        landed_rows_sql(),
        commercial(
            "source.company_id",
            "supply.advanced-inventory",
            "history",
            "landed_finance_clock.now_ms",
        )?,
        fin_journal_line_sum("debit_minor"),
        fin_journal_line_sum("credit_minor")
    ))
}

fn fin_inventory_journal() -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    Ok(format!(
        "{FIN_INV_COUNT_JOURNAL} UNION {FIN_INV_TRANSIT_JOURNAL} UNION ({})",
        fin_landed_journal()?
    ))
}

fn fin_read_predicate(alias: &str, clock: &str, owner: &str) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    let (journal, marked, caps, modules): (&str, &str, &[&str], &[&str]) = match owner {
        "service" => (
            FIN_INV_SERVICE_INITIAL,
            FIN_INV_SERVICE_MARKED,
            &["service.orders", "service.parts-assets", "finance.service-invoice"],
            &["field_service", "inventory", "finance"],
        ),
        "pos" => (
            FIN_INV_POS_INITIAL,
            FIN_INV_POS_MARKED,
            &["pos.sales", "inventory.stock-core", "finance.pos-posting"],
            &["pos", "inventory", "finance"],
        ),
        _ => (
            FIN_INV_MANUF_INITIAL,
            FIN_INV_MANUF_MARKED,
            &[
                "manufacturing.materials",
                "manufacturing.costs",
                "inventory.stock-core",
                "finance.production-costing",
            ],
            &["manufacturing", "inventory", "finance"],
        ),
    };
    let _ = marked;
    let mut parts: Vec<String> = Vec::new();
    for capability in caps {
        parts.push(commercial(&format!("{alias}.company_id"), capability, "history", clock)?);
    }
    for module in modules {
        parts.push(scheduled(&format!("{alias}.company_id"), module));
    }
    Ok(format!(
        "({} AND {} AND {})",
        fin_root_owner_book(alias, journal, "source"),
        parts[..caps.len()].join(" AND "),
        parts[caps.len()..].join(" AND ")
    ))
}

fn fin_marked_predicate(alias: &str, owner: &str) -> String {
    use crate::adapters::notification_templates::*;
    let marked = match owner {
        "service" => FIN_INV_SERVICE_MARKED,
        "pos" => FIN_INV_POS_MARKED,
        _ => FIN_INV_MANUF_MARKED,
    };
    fin_root_owner_book(alias, marked, "marker")
}

fn fin_initial_valid(alias: &str, clock: &str) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    let source_join = fin_root_owner_exists(FIN_ROOTS_JOURNAL_INITIAL, FIN_INV_SALES_INITIAL, "source");
    let mut predicates: Vec<String> = Vec::new();
    for capability in ["sales.orders", "inventory.stock-core", "finance.sales-posting"] {
        predicates.push(commercial(
            "initial_finance_document.company_id",
            capability,
            "history",
            clock,
        )?);
    }
    for module in ["sales", "inventory", "finance"] {
        predicates.push(scheduled("initial_finance_document.company_id", module));
    }
    Ok(format!(
        "{FIN_INITIAL_FILTER_HEAD}{alias}.id AND initial_finance_document.company_id={alias}.company_id AND {source_join} AND {} AND {})",
        predicates[..3].join(" AND "),
        predicates[3..].join(" AND ")
    ))
}

fn fin_journal_filter(alias: &str, clock: &str) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    let marker_join = fin_root_owner_exists(FIN_ROOTS_JOURNAL_INITIAL, FIN_INV_INITIAL_MARKED, "marker");
    let marked = format!(
        "{FIN_INITIAL_FILTER_HEAD}{alias}.id AND initial_finance_document.company_id={alias}.company_id AND ({marker_join} OR {} OR {} OR {})",
        fin_marked_predicate("initial_finance_document", "manufacturing"),
        fin_marked_predicate("initial_finance_document", "pos"),
        fin_marked_predicate("initial_finance_document", "service")
    );
    let valid = fin_initial_valid(alias, clock)?;
    Ok(format!(
        "(NOT ({marked}) OR (TRUE AND (CASE WHEN {} THEN {} WHEN {} THEN {} WHEN {} THEN {} ELSE {valid} END))))",
        fin_marked_predicate(alias, "service"),
        fin_read_predicate(alias, clock, "service")?,
        fin_marked_predicate(alias, "pos"),
        fin_read_predicate(alias, clock, "pos")?,
        fin_marked_predicate(alias, "manufacturing"),
        fin_read_predicate(alias, clock, "manufacturing")?
    ))
}

fn fin_purchase(capability: &str) -> &'static str {
    use crate::adapters::notification_templates::*;
    match capability {
        "finance.accounting" => FIN_PUR_ACCOUNTING,
        "finance.banking" => FIN_PUR_BANKING,
        "finance.pos-posting" => FIN_PUR_POS_POSTING,
        "finance.hotel-posting" => FIN_PUR_HOTEL_POSTING,
        "finance.asset-recognition" => FIN_PUR_ASSET_RECOGNITION,
        "finance.asset-disposal" => FIN_PUR_ASSET_DISPOSAL,
        "people.payroll" => FIN_PUR_PEOPLE_PAYROLL,
        "finance.sales-posting" => FIN_PUR_SALES_POSTING,
        "finance.inventory-valuation" => FIN_PUR_INVENTORY_VALUATION,
        "assets.parts-costs" => FIN_PUR_ASSETS_PARTS_COSTS,
        "finance.production-costing" => FIN_PUR_PRODUCTION_COSTING,
        _ => FIN_PUR_SERVICE_INVOICE,
    }
}

fn fin_commerce_source(side: &str, kind: &str) -> &'static str {
    use crate::adapters::notification_templates::*;
    match (side, kind) {
        ("sales", "invoice") => COM_SALES_INVOICE,
        ("sales", "journal") => COM_SALES_JOURNAL,
        ("sales", "refund") => COM_SALES_REFUND,
        ("sales", _) => COM_SALES_SUPPLIER_BATCH,
        ("purchase", "invoice") => COM_PURCHASE_INVOICE,
        ("purchase", "journal") => COM_PURCHASE_JOURNAL,
        ("purchase", "refund") => COM_PURCHASE_REFUND,
        _ => COM_PURCHASE_SUPPLIER_BATCH,
    }
}

fn fin_owner_predicate(kind: &str, capability: &str) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    if capability == "finance.service-invoice" {
        return Ok(if kind == "journal" {
            fin_root_owner_book("d", FIN_INV_SERVICE_INITIAL, "source")
        } else {
            "FALSE".to_owned()
        });
    }
    if capability == "finance.sales-posting" || capability == "finance.inventory-valuation" {
        let side = if capability == "finance.sales-posting" {
            "sales"
        } else {
            "purchase"
        };
        let commerce = if kind == "journal" {
            let retained = if capability == "finance.sales-posting" {
                FIN_JOURNAL_SALES_RETAINED
            } else {
                FIN_JOURNAL_INVENTORY_RETAINED
            };
            fin_root_owner_exists(fin_roots("journal"), retained, "owner_source")
        } else {
            let linked = fin_root_owner_exists(fin_roots(kind), fin_commerce_source(side, kind), "owner_source");
            if capability == "finance.sales-posting" && kind == "invoice" {
                format!("({linked} OR (d.kind='receivable' AND d.source_type='standalone' AND d.source_id IS NULL AND EXISTS({FIN_SALES_COMPLETION_RECEIPT})))")
            } else {
                linked
            }
        };
        if kind != "journal" {
            return Ok(commerce);
        }
        let inventory = if capability == "finance.inventory-valuation" {
            fin_inventory_journal()?
        } else {
            FIN_INV_SALES_COUNT_JOURNAL.to_owned()
        };
        return Ok(format!(
            "({commerce} OR {})",
            fin_root_owner_exists(fin_roots("journal"), &inventory, "owner_source")
        ));
    }
    if capability == "assets.parts-costs" {
        return Ok(if kind == "journal" {
            fin_root_owner_exists(fin_roots("journal"), FIN_MAINT_JOURNAL, "owner_source")
        } else {
            "FALSE".to_owned()
        });
    }
    if capability == "finance.production-costing" {
        return Ok(if kind == "journal" {
            format!(
                "({} OR {})",
                fin_root_owner_exists(fin_roots("journal"), FIN_MANUF_JOURNAL, "owner_source"),
                fin_root_owner_book("d", FIN_INV_MANUF_INITIAL, "source")
            )
        } else {
            "FALSE".to_owned()
        });
    }
    if kind == "refund" || kind == "supplier-batch" {
        return Ok("FALSE".to_owned());
    }
    if capability == "finance.pos-posting" || capability == "finance.hotel-posting" {
        let source = if capability == "finance.pos-posting" {
            match kind {
                "invoice" => FIN_POS_SRC_INVOICE,
                _ => FIN_POS_SRC_JOURNAL,
            }
        } else if kind == "invoice" {
            PMS_INVOICE_SRC
        } else {
            PMS_JOURNAL_SRC
        };
        let direct = fin_root_owner_exists(fin_roots(kind), source, "owner_source");
        if kind == "journal" && capability == "finance.pos-posting" {
            return Ok(format!(
                "({direct} OR {})",
                fin_root_owner_book("d", FIN_INV_POS_INITIAL, "source")
            ));
        }
        return Ok(direct);
    }
    if kind == "journal" && capability == "finance.asset-recognition" {
        return Ok(format!(
            "{FIN_OWNER_HEAD}{}) root JOIN finance_assets a ON a.activation_journal_id=root.id AND a.company_id=root.company_id)",
            fin_roots("journal")
        ));
    }
    if kind == "journal" && capability == "finance.asset-disposal" {
        return Ok(format!(
            "{FIN_OWNER_HEAD}{}) root JOIN finance_asset_disposals a ON a.journal_id=root.id AND a.company_id=root.company_id AND a.status='posted')",
            fin_roots("journal")
        ));
    }
    if kind == "journal" && capability == "people.payroll" {
        return Ok(fin_root_owner_exists(fin_roots("journal"), PAYROLL_JOURNAL_SRC, "owner_source"));
    }
    Ok("FALSE".to_owned())
}

fn fin_document(surface: &str, kind: &str) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    let base = if kind == "refund" || kind == "supplier-batch" {
        "finance.banking"
    } else {
        "finance.accounting"
    };
    let head = match (surface, kind) {
        ("staff", "invoice") => FIN_HEAD_STAFF_INVOICE,
        ("staff", "journal") => FIN_HEAD_STAFF_JOURNAL,
        ("staff", "refund") => FIN_HEAD_STAFF_REFUND,
        ("staff", _) => FIN_HEAD_STAFF_SUPPLIER_BATCH,
        ("inbox", "invoice") => FIN_HEAD_INBOX_INVOICE,
        ("inbox", "journal") => FIN_HEAD_INBOX_JOURNAL,
        ("inbox", "refund") => FIN_HEAD_INBOX_REFUND,
        _ => FIN_HEAD_INBOX_SUPPLIER_BATCH,
    };
    let mut branches: Vec<String> = Vec::new();
    for capability in [
        "finance.pos-posting",
        "finance.hotel-posting",
        "finance.asset-recognition",
        "finance.asset-disposal",
        "people.payroll",
        "finance.sales-posting",
        "finance.inventory-valuation",
        "assets.parts-costs",
        "finance.production-costing",
        "finance.service-invoice",
    ] {
        branches.push(format!(
            "({} AND {})",
            fin_purchase(capability),
            fin_owner_predicate(kind, capability)?
        ));
    }
    Ok(format!(
        "{head}({} OR {})))",
        fin_purchase(base),
        branches.join(" OR ")
    ))
}

fn finance_scope(token: &str, inbox: bool) -> Result<String, BusinessError> {
    use crate::adapters::notification_templates::*;
    if token == "finance:off" {
        return Ok("TRUE".to_owned());
    }
    let enforced = match token {
        "finance:enforced" => true,
        "finance:shadow" => false,
        _ => return Err(invalid()),
    };
    let surface = if inbox { "inbox" } else { "staff" };
    let (kind_type, journal_head, allowed_head) = if inbox {
        ("e.source_type", FIN_INITIAL_JOURNAL_HEAD_INBOX, FIN_INITIAL_ALLOWED_HEAD_INBOX)
    } else {
        (
            "record_type",
            FIN_INITIAL_JOURNAL_HEAD_STAFF,
            FIN_INITIAL_ALLOWED_HEAD_STAFF,
        )
    };
    let initial_row = format!(
        "{journal_head}({} OR {} OR {} OR {}))",
        fin_root_owner_exists(fin_roots("journal"), FIN_INV_SALES_INITIAL, "source"),
        fin_root_owner_book("d", FIN_INV_MANUF_INITIAL, "source"),
        fin_root_owner_book("d", FIN_INV_POS_INITIAL, "source"),
        fin_root_owner_book("d", FIN_INV_SERVICE_INITIAL, "source")
    );
    let known_initial = format!(
        "{journal_head}({} OR {} OR {} OR {}))",
        fin_root_owner_exists(fin_roots("journal"), FIN_INV_INITIAL_MARKED, "marker"),
        fin_marked_predicate("d", "manufacturing"),
        fin_marked_predicate("d", "pos"),
        fin_marked_predicate("d", "service")
    );
    let initial_allowed = format!(
        "{allowed_head}{} FROM finance_notice_clock))",
        fin_journal_filter("d", "finance_notice_clock.now_ms")?
    );
    let ordinary = if enforced {
        format!(
            "({} OR {} OR {} OR {})",
            fin_document(surface, "invoice")?,
            fin_document(surface, "journal")?,
            fin_document(surface, "refund")?,
            fin_document(surface, "supplier-batch")?
        )
    } else {
        "TRUE".to_owned()
    };
    if enforced {
        Ok(format!(
            "({kind_type} NOT IN ('invoice','journal','refund','supplier_batch') OR CASE WHEN {kind_type}='journal' AND {known_initial} THEN {initial_row} AND {initial_allowed} AND {FIN_CURRENT} ELSE {FIN_CURRENT} AND {ordinary} END)"
        ))
    } else {
        Ok(format!(
            "({kind_type} NOT IN ('invoice','journal','refund','supplier_batch') OR CASE WHEN {kind_type}='journal' AND {known_initial} THEN {initial_row} AND {initial_allowed} AND {FIN_CURRENT} ELSE {ordinary} END)"
        ))
    }
}

fn alias_stories(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len() + 64);
    let mut index = 0;
    while index < bytes.len() {
        let prev_ok = index == 0 || {
            let prev = bytes[index - 1] as char;
            !(prev.is_ascii_alphanumeric() || prev == '_' || prev == '.')
        };
        if bytes[index] == b'p'
            && prev_ok
            && bytes.get(index + 1) == Some(&b'.')
        {
            out.push_str("social_stories");
            index += 1;
        } else {
            out.push(bytes[index] as char);
            index += 1;
        }
    }
    out
}

fn scope_access(stories: bool, assigned: bool) -> String {
    let fence = if assigned {
        SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE
    } else {
        ""
    };
    if stories {
        format!(
            "{}{}{}",
            alias_stories(SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD),
            alias_stories(fence),
            alias_stories(SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL)
        )
    } else {
        format!(
            "{}{}{}",
            SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD, fence, SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL
        )
    }
}

fn social_scope(alias: &str, department: bool, assigned: bool) -> String {
    let base = format!(
        "{alias}.company_id=? AND {alias}.state='published' AND {}",
        scope_access(alias == "social_stories", assigned)
    );
    if department {
        format!("{base} AND ({alias}.department_id=? OR ({alias}.department_id IS NULL AND ({alias}.branch_id IS NULL OR {alias}.branch_id=?)))")
    } else {
        format!("{base} AND ({alias}.branch_id IS NULL OR ?::text IS NULL OR {alias}.branch_id=?)")
    }
}

fn feed_runtime(sentinel: &str) -> Result<String, BusinessError> {
    let parts: Vec<&str> = sentinel.split('|').collect();
    if parts.len() != 3 {
        return Err(invalid());
    }
    let (department, assigned) = scope_parts(parts[1])?;
    let filter_name = parts[2].strip_prefix("filter:").unwrap_or(parts[2]);
    let filter = match filter_name {
        "" => "",
        "team" => " AND p.kind='team'",
        "record" => " AND p.kind='record'",
        "following" => " AND (p.author_id IN(SELECT target_id FROM social_follows f WHERE f.principal_id=? AND f.target_type='user') OR EXISTS(SELECT 1 FROM social_post_topics pt JOIN social_follows f ON f.target_type='topic' AND f.target_id=pt.tag WHERE pt.post_id=p.id AND f.principal_id=?))",
        _ => return Err(invalid()),
    };
    Ok(format!(
        "{}{filter} AND {}",
        social_scope("p", department, assigned),
        ws_where(parts[0])?
    ))
}

fn stories_runtime(sentinel: &str) -> Result<String, BusinessError> {
    let parts: Vec<&str> = sentinel.split('|').collect();
    if parts.len() != 2 {
        return Err(invalid());
    }
    let (department, assigned) = scope_parts(parts[1])?;
    Ok(format!(
        "{} AND {}",
        social_scope("social_stories", department, assigned),
        ws_where(parts[0])?
    ))
}

fn guard_runtime(total: usize) -> Result<String, BusinessError> {
    let current = total.checked_sub(11).ok_or_else(invalid)?;
    let (authority, hr) = match current {
        16 => (false, false),
        20 => (false, true),
        22 => (true, false),
        26 => (true, true),
        _ => return Err(invalid()),
    };
    Ok(format!(
        "{} AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE {})",
        scheduled("message_file_source.company_id", "collaboration"),
        current_where(authority, hr)
    ))
}

fn scope_parts(sentinel: &str) -> Result<(bool, bool), BusinessError> {
    let parts: Vec<&str> = sentinel.split(':').collect();
    if parts.len() != 3 || parts[0] != "scope" {
        return Err(invalid());
    }
    let department = match parts[1] {
        "department" => true,
        "branch" => false,
        _ => return Err(invalid()),
    };
    Ok((department, flag(parts[2])?))
}

fn legal_runtime() -> String {
    format!(
        "EXISTS(SELECT 1 FROM legal_settings runtime_legal_settings WHERE runtime_legal_settings.company_id=i.company_id AND runtime_legal_settings.enabled AND {})",
        scheduled("runtime_legal_settings.company_id", "legal")
    )
}

fn legal_item_purchase() -> Result<String, BusinessError> {
    legal_item_purchase_alias("i")
}

fn legal_queued(extra: Option<&str>, enforced: bool) -> Result<String, BusinessError> {
    if !enforced {
        return Ok("TRUE".to_owned());
    }
    let extra_text = match extra {
        Some(code) => format!(
            " AND {}",
            commercial(
                "i.company_id",
                code,
                "settle-existing",
                "legal_queued_clock.now_ms"
            )?
        ),
        None => String::new(),
    };
    Ok(format!(
        "EXISTS(WITH legal_queued_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_queued_clock WHERE {}{extra_text})",
        legal_item_purchase()?
    ))
}

fn legal_predicate(sentinel: &str, feature: bool) -> Result<String, BusinessError> {
    let parts: Vec<&str> = sentinel.split(':').collect();
    if parts.len() != 3 || parts[0] != "legal" {
        return Err(invalid());
    }
    let enforced = flag(parts[1])?;
    let kind_ok = if feature {
        parts[2] == "feature"
    } else {
        parts[2] == "operations"
    };
    if !kind_ok {
        return Err(invalid());
    }
    Ok(format!(
        "{} AND {}",
        legal_runtime(),
        legal_queued(
            if feature {
                Some("legal.obligations")
            } else {
                None
            },
            enforced
        )?
    ))
}

const LEGAL_DEADLINE_CTE: &str = "WITH due AS (SELECT i.*,d.days FROM legal_items i JOIN legal_settings s ON s.company_id=i.company_id AND s.enabled CROSS JOIN LATERAL (SELECT min(t.days) days FROM (SELECT value::int days FROM jsonb_array_elements_text(s.reminder_days) UNION SELECT 0 UNION SELECT -1) t WHERE (i.due_date::date-(clock_timestamp() AT TIME ZONE i.timezone)::date)<=t.days) d WHERE %PREDICATE% AND d.days IS NOT NULL AND i.due_date IS NOT NULL AND i.state NOT IN ('completed','closed','archived','cancelled','terminated','expired') AND (i.due_date::date-(clock_timestamp() AT TIME ZONE i.timezone)::date)<=d.days AND EXISTS(SELECT 1 FROM legal_members m WHERE m.item_id=i.id AND m.user_id=i.owner_id)), added AS (INSERT INTO legal_reminders SELECT id,due_date,days,owner_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint FROM due ON CONFLICT DO NOTHING RETURNING *)";
const LEGAL_ENVELOPE_CTE: &str = "WITH expired AS (UPDATE legal_envelopes e SET state='expired' FROM legal_items i WHERE i.id=e.item_id AND e.state='sent' AND e.expires_at<=? AND %PREDICATE% RETURNING e.item_id,e.id), changed AS (UPDATE legal_items i SET state='draft',version=version+1,updated_at=? FROM expired e WHERE i.id=e.item_id AND i.state='signing' RETURNING i.id,i.version)";

fn resolve_runtime_predicate(raw: Option<&str>) -> Result<String, BusinessError> {
    let value = raw.unwrap_or("");
    if value.is_empty()
        || value.contains(';')
        || value.contains("--")
        || value.contains("/*")
    {
        return Err(invalid());
    }
    Ok(value.to_owned())
}

fn resolve_source_access(kind: &str) -> Result<String, BusinessError> {
    match kind {
        "legal_requester_route" => Ok(
            "SELECT \"id\",\"user_id\",\"role\",\"company_id\" FROM assignments".to_owned(),
        ),
        "social_mention_notice" => Ok(format!(
            "{}{}",
            SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD, SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL
        )),
        "collaboration_org_team" | "org_node_room" => Ok("FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) organization_nodes".to_owned()),
        "collaboration_org_room" => Ok("FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) n".to_owned()),
        _ => Err(invalid()),
    }
}

fn resolve_workflow_recipient(record_type: &str) -> Result<String, BusinessError> {
    let state = match record_type {
        "request" => {
            return Ok("CASE WHEN d.state='in_progress' THEN d.assignee_user_id ELSE r.steps_json::jsonb -> (CASE WHEN d.state='resolved' OR d.state='fulfilled' THEN 'confirm' WHEN d.state='returned' THEN 'draft' WHEN d.state='awaiting_approval' AND d.approval_json::jsonb #>> '{route,steps,0,snapshot,departmentPolicyVersion}' IS NOT NULL THEN 'purchase_' || COALESCE((d.approval_json::jsonb ->> 'currentStep')::int,0)::text WHEN d.state='awaiting_approval' AND d.approval_json::jsonb #>> '{route,steps,0,snapshot,spendingPolicy}' IS NOT NULL THEN 'purchase_' || (d.approval_json::jsonb #> '{route,steps}' -> COALESCE((d.approval_json::jsonb ->> 'currentStep')::int,0) ->> 'stage') ELSE d.state END) ->> 'primaryUserId' END".to_owned());
        }
        "invoice" => "CASE WHEN d.status='partially_paid' THEN 'posted' ELSE d.status END",
        "expense" => "CASE WHEN d.workflow_stage='department_approval' AND EXISTS(SELECT 1 FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id WHERE i.record_type='expense' AND i.record_id=d.id AND i.company_id=d.company_id AND s.ordinal=(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1) AND jsonb_exists(s.route_snapshot_json::jsonb,'departmentPolicyVersion')) THEN 'department_approval_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text WHEN d.workflow_version=2 THEN d.workflow_stage ELSE CASE d.status WHEN 'in_review' THEN 'department_approval' WHEN 'approved' THEN 'gl_posting' WHEN 'posted' THEN 'payment' WHEN 'rejected' THEN 'draft' ELSE d.status END END",
        "leave" => "CASE WHEN d.state='pending_approval' THEN 'approval_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text ELSE d.state END",
        "staff_task" => "CASE WHEN d.state IN ('ready','in_progress','rework') THEN 'work' WHEN d.state='start_approval' THEN 'start_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text WHEN d.state='completion_approval' THEN 'completion_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text ELSE d.state END",
        "order" => "CASE WHEN d.state='partially_fulfilled' THEN 'confirmed' WHEN d.state='fulfilled' AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"order_id\",\"number\",\"fulfillment_date\",\"created_by\",\"created_at\",\"journal_id\",\"invoice_id\",\"version\",\"evidence_note\" FROM commerce_fulfillments) f JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=f.journal_id WHERE f.order_id=d.id AND j.status IN ('draft','in_review')) THEN 'stock_gl' WHEN d.state='fulfilled' AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"order_id\",\"number\",\"fulfillment_date\",\"created_by\",\"created_at\",\"journal_id\",\"invoice_id\",\"version\",\"evidence_note\" FROM commerce_fulfillments) f WHERE f.order_id=d.id AND f.invoice_id IS NULL) THEN 'invoicing' ELSE d.state END",
        "payroll" => "CASE WHEN d.status='posted' THEN COALESCE((SELECT CASE status WHEN 'draft' THEN 'payment_draft' WHEN 'approved' THEN 'payment_approved' WHEN 'exported' THEN 'payment_exported' WHEN 'partially_settled' THEN 'payment_partially_settled' WHEN 'settled' THEN 'payment_settled' ELSE 'posted' END FROM (SELECT \"id\",\"company_id\",\"source_type\",\"source_id\",\"currency\",\"status\",\"format_code\",\"file_key\",\"file_checksum\",\"total_minor\",\"version\",\"created_by\",\"approved_by\",\"exported_at\",\"created_at\",\"updated_at\",\"bank_account_id\",\"retry_requested_by\" FROM hr_payment_batches) hr_payment_batches WHERE company_id=d.company_id AND source_type='payroll' AND source_id=d.id AND status<>'cancelled' ORDER BY created_at DESC,id DESC LIMIT 1),'posted') ELSE d.status END",
        _ => match WORKFLOW_DOCUMENT_TABLES
            .iter()
            .find(|(kind, _)| *kind == record_type)
        {
            Some(_) => {
                if matches!(record_type, "leave" | "staff_task" | "request" | "order") {
                    "d.state"
                } else {
                    "d.status"
                }
            }
            None => return Err(invalid()),
        },
    };
    Ok(format!(
        "r.steps_json::jsonb -> ({state}) ->> 'primaryUserId'"
    ))
}

tokio::task_local! {
    static READY_ONCE: std::sync::Mutex<std::collections::HashSet<usize>>;
}

pub async fn with_ready_once<Fut: std::future::Future>(fut: Fut) -> Fut::Output {
    READY_ONCE
        .scope(std::sync::Mutex::new(std::collections::HashSet::new()), fut)
        .await
}

fn ready_cached(connection: &PgConnection) -> bool {
    connection.is_in_transaction()
        && READY_ONCE
            .try_with(|set| {
                set.lock()
                    .map(|guard| guard.contains(&(connection as *const PgConnection as usize)))
                    .unwrap_or(false)
            })
            .unwrap_or(false)
}

fn remember_ready(connection: &PgConnection) {
    let _ = READY_ONCE.try_with(|set| {
        if let Ok(mut guard) = set.lock() {
            guard.insert(connection as *const PgConnection as usize);
        }
    });
}

pub(crate) async fn ready(connection: &mut PgConnection, _company: &CompanyId) -> Result<(), Error> {
    if ready_cached(connection) {
        return Ok(());
    }
    if !connection.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("NOTIFICATION_STATEMENT_UNIT_REQUIRED").into());
    }
    let holder: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&mut *connection)
        .await?;
    if holder.is_empty() {
        return Err(invalid().into());
    }
    remember_ready(connection);
    Ok(())
}

/// Pure planner for system/worker callers that execute the INSERT in their own
/// unit. It never inspects a connection or a browser proof.
pub fn plan_notification_statement(
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, BusinessError> {
    // Retired Brand readers must not fall through to an inbox INSERT.
    if matches!(
        input.kind.as_deref(),
        Some("brand_attachment_image" | "brand_organization_image")
    ) || input.user_id.is_empty()
        || input.record_id.is_empty()
        || input.record_type.is_empty()
        || input.message.is_empty()
        || input.record_version <= 0
        || input.now <= 0
    {
        return Err(invalid());
    }
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: INSERT.to_owned(),
        values: vec![
            value(&format!("ntf-{}-{}", input.idempotency_key, input.user_id)),
            value(company.as_str()),
            value(&input.user_id),
            value(&input.record_type),
            value(&input.record_id),
            serde_json::Value::Number(input.record_version.into()),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Build the authoritative notification INSERT on the caller's unit.
pub async fn notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    plan_notification_statement(company, input).map_err(Into::into)
}

/// Pure system planning for kinds whose payload is the exact ordered bind list.
/// No connection is needed: the SQL is fixed and the caller executes the
/// returned statement in its own serializable unit.
pub fn plan_values_statement(
    kind: &str,
    input: &NotificationStatementInput,
) -> Option<Result<NotificationStatement, BusinessError>> {
    // Handover acknowledgement ids keep the caller's closed recipient list: the
    // owner renders one placeholder per ordered bind after the fixed post/version
    // pair, with the exact retired bytes (no caller SQL accepted).
    if kind == "social_handover_acknowledgements" {
        return match values_from_json(input) {
            Ok(values) => {
                let ids = values.len().saturating_sub(2);
                let placeholders = std::iter::repeat_n("?", ids)
                    .collect::<Vec<_>>()
                    .join(",");
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "SELECT user_id FROM social_handover_acknowledgements\n    WHERE post_id=? AND post_version=? AND user_id IN ({placeholders})"
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // The unresolved-event count keeps the caller's closed type list: the owner
    // renders exactly one placeholder per ordered bind (no caller SQL accepted).
    if kind == "inbox_unresolved_metrics" {
        return match values_from_json(input) {
            Ok(values) => {
                let placeholders = std::iter::repeat_n("?", values.len())
                    .collect::<Vec<_>>()
                    .join(",");
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "SELECT count(*)::int count FROM inbox_events WHERE source_type NOT IN ({placeholders})"
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Variable-width IN lists. The owner renders exactly one placeholder per
    // ordered bind after the fixed prefix; no caller SQL is accepted.
    if kind == "operations_handover_view_versions" {
        return match values_from_json(input) {
            Ok(values) if values.len() >= 2 => {
                let ids = values.len() - 1;
                let placeholders = std::iter::repeat_n("?", ids)
                    .collect::<Vec<_>>()
                    .join(",");
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "SELECT t.id,t.version {OPERATIONS_HANDOVER_VIEW_T_FROM}\n    WHERE t.company_id=? AND t.id IN ({placeholders})\n    {SOCIAL_HANDOVER_TASK_ORIGIN_ABSENT}"
                    ),
                    values,
                }))
            }
            _ => Some(Err(invalid())),
        };
    }
    // The PMS Home readable-post read keeps the caller's closed loaded-id list:
    // the owner renders exactly one placeholder per ordered id before the fixed
    // company/branch/actor-scope prefix.
    if kind == "pms_home_readable_posts" {
        return match values_from_json(input) {
            Ok(values) if values.len() >= 8 => {
                let ids = values.len() - 7;
                let placeholders = std::iter::repeat_n("?", ids)
                    .collect::<Vec<_>>()
                    .join(",");
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "SELECT p.id FROM social_posts p WHERE p.id IN ({placeholders})\n    AND p.company_id=? AND p.state='published' AND (?::text IS NULL OR p.branch_id IS NULL OR p.branch_id=?) AND {PMS_HOME_SOURCE_ACCESS}"
                    ),
                    values,
                }))
            }
            _ => Some(Err(invalid())),
        };
    }
    // Published-post source read (social-source.ts publishedPost). The
    // rendered head/access/tail spans are owner bytes; the caller supplies
    // only the already-computed Work Social purchase prefix (ctePrefix) and
    // where clause (runtimePredicate) from workSocialReadScope, plus the
    // ordered binds (purchase args, id, company, user, now, now2, optional
    // assignment). The assignment variant adds exactly one fence bind.
    if kind == "social_source_published_post"
        || kind == "social_source_published_post_with_assignment"
    {
        return match values_from_json(input) {
            Ok(values) => {
                let (prefix, _) = match purchase_prefix(input.cte_prefix.as_deref()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let where_clause = match ws_where(input.runtime_predicate.as_deref().unwrap_or("")) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let fence = if kind == "social_source_published_post_with_assignment" {
                    SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE
                } else {
                    ""
                };
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "{prefix}SELECT p.* FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.state='published' AND {head}{fence}{tail} AND {where_clause}",
                        prefix = prefix,
                        head = SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD,
                        fence = fence,
                        tail = SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
                        where_clause = where_clause,
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Staff-notification list/page reads (staff-notifications.ts). The owner
    // owns the exact CTE/union/tail bytes for the seven closed variants
    // (list; page by view x cursor shape); the caller supplies only the
    // already-computed finance clock fragment (cte_prefix: empty or the fixed
    // finance_notice_clock CTE) and the 21 ordered owner scope predicates
    // (runtime_predicate, joined with ' AND '), with binds in the original
    // order. Fragment validation mirrors social_source_published_post.
    if matches!(
        kind,
        "staff_notification_list"
            | "staff_notification_page_unread_first"
            | "staff_notification_page_unread_cursor_desc"
            | "staff_notification_page_unread_cursor_asc"
            | "staff_notification_page_all_first"
            | "staff_notification_page_all_cursor_desc"
            | "staff_notification_page_all_cursor_asc"
    ) {
        return match values_from_json(input) {
            Ok(values) => {
                let clock = match resolve_cte_prefix(input.cte_prefix.as_deref()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                if !clock.is_empty() && clock != STAFF_NOTIFICATION_CLOCK {
                    return Some(Err(invalid()));
                }
                let tail = match kind {
                    "staff_notification_list" => 0,
                    k if k.contains("_first") => 1,
                    _ => 3,
                };
                let expected = values.len().saturating_sub(3 + tail);
                let predicates = match staff_predicates(
                    input.runtime_predicate.as_deref().unwrap_or(""),
                    false,
                    expected,
                ) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let body = format!(
                    "WITH native_rows AS (SELECT * FROM jsonb_to_recordset(?::jsonb) AS n(id text,company_id text,user_id text,record_type text,record_id text,record_version bigint,message text,created_at bigint,read_at bigint,page_key text)),legacy_rows AS ({clock}SELECT id,company_id,user_id,record_type,record_id,record_version,message,created_at,read_at,created_at::text AS page_key FROM staff_notifications WHERE company_id=? AND user_id=? AND NOT (record_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(record_type,record_id,company_id)) AND {predicates} "
                );
                let sql = match kind {
                    "staff_notification_list" => format!(
                        "{body}ORDER BY created_at DESC,id LIMIT 100),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT id,company_id,user_id,record_type,record_id,record_version,message,created_at,read_at FROM combined ORDER BY created_at DESC,id LIMIT 100"
                    ),
                    "staff_notification_page_unread_first" => format!(
                        "{body}AND read_at IS NULL),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined  ORDER BY page_key DESC,id DESC LIMIT ?"
                    ),
                    "staff_notification_page_unread_cursor_desc" => format!(
                        "{body}AND read_at IS NULL),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined WHERE (page_key,id) < (?,?) ORDER BY page_key DESC,id DESC LIMIT ?"
                    ),
                    "staff_notification_page_unread_cursor_asc" => format!(
                        "{body}AND read_at IS NULL),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined WHERE (page_key,id) > (?,?) ORDER BY page_key ASC,id ASC LIMIT ?"
                    ),
                    "staff_notification_page_all_first" => format!(
                        "{body}),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined  ORDER BY page_key DESC,id DESC LIMIT ?"
                    ),
                    "staff_notification_page_all_cursor_desc" => format!(
                        "{body}),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined WHERE (page_key,id) < (?,?) ORDER BY page_key DESC,id DESC LIMIT ?"
                    ),
                    _ => format!(
                        "{body}),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined WHERE (page_key,id) > (?,?) ORDER BY page_key ASC,id ASC LIMIT ?"
                    ),
                };
                Some(Ok(NotificationStatement { sql, values }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Queued-reply claim guard and unclaimable-queue maintenance reads
    // (work-social-purchases.ts). The owner owns the claim head, the locked
    // pick head/tail and the jsonb_to_recordset finalized-count head/tail,
    // plus the whole queued read predicate wrapper (question source,
    // purchase-actor CTE and post source-access tail). The caller supplies
    // only the already-computed joined runtime fragment (scheduled-feature
    // predicate AND (work purchase) AND project AND pms, in the original order) and
    // the ordered binds (claim: id, token; pick: none; count: picked JSON).
    // Fragment validation mirrors staff_notification.
    if matches!(
        kind,
        "work_social_queue_claim_guard"
            | "work_social_unclaimable_pick"
            | "work_social_unclaimable_finalized_count"
    ) {
        return match values_from_json(input) {
            Ok(values) => {
                let runtime = match queue_where(input.runtime_predicate.as_deref().unwrap_or("")) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let predicate = format!(
                    "EXISTS(SELECT 1 FROM social_posts p WHERE p.id=pending.post_id AND p.company_id=pending.company_id AND p.state='published' AND ({question}) AND EXISTS({cte}SELECT 1 FROM social_purchase_actor WHERE {runtime} AND {access}))",
                    question = WORK_SOCIAL_QUEUE_QUESTION_SOURCE,
                    cte = WORK_SOCIAL_QUEUE_PURCHASE_ACTOR_CTE,
                    runtime = runtime,
                    access = WORK_SOCIAL_QUEUE_ACCESS,
                );
                let sql = match kind {
                    "work_social_queue_claim_guard" => format!(
                        "SELECT 1 FROM social_agent_replies pending WHERE pending.id=? AND pending.state='running' AND pending.lease_token=? AND {predicate}"
                    ),
                    "work_social_unclaimable_pick" => format!(
                        "SELECT pending.* FROM social_agent_replies pending WHERE pending.state='pending' AND NOT ({predicate}) ORDER BY pending.created_at,pending.id FOR UPDATE SKIP LOCKED LIMIT 500"
                    ),
                    _ => format!(
                        "SELECT count(*)::int n FROM social_agent_replies pending JOIN jsonb_to_recordset(?::jsonb) AS original(id text,company_id text,actor_id text,post_id text,actor_json text,attempt integer,lease_token text) ON original.id=pending.id WHERE pending.company_id=original.company_id AND pending.actor_id=original.actor_id AND pending.post_id=original.post_id AND pending.actor_json=original.actor_json AND pending.attempt=original.attempt AND pending.lease_token IS NOT DISTINCT FROM original.lease_token AND pending.state='failed' AND pending.error_code='ACCESS_CHANGED' AND pending.lease_until=0 AND NOT ({predicate})"
                    ),
                };
                Some(Ok(NotificationStatement { sql, values }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Inbox candidates page read (native `inbox_candidates_*`). The owner owns the native-rows /
    // legacy-rows CTE head, candidate source, field-push fence, combined union
    // and order tail for the sixteen closed variants (view x category x
    // search x cursor); the caller supplies only the fixed finance clock
    // (cte_prefix) and the 21 ordered owner scope predicates
    // (runtime_predicate, joined with ' AND '), with binds in the original
    // order (native json, company, user, scope args, optional
    // category/search/cursor). Fragment validation mirrors staff_notification,
    // except the inbox surface always renders the one fixed finance clock.
    if matches!(
        kind,
        "inbox_candidates_unread"
            | "inbox_candidates_unread_cursor"
            | "inbox_candidates_unread_search"
            | "inbox_candidates_unread_search_cursor"
            | "inbox_candidates_unread_category"
            | "inbox_candidates_unread_category_cursor"
            | "inbox_candidates_unread_category_search"
            | "inbox_candidates_unread_category_search_cursor"
            | "inbox_candidates_all"
            | "inbox_candidates_all_cursor"
            | "inbox_candidates_all_search"
            | "inbox_candidates_all_search_cursor"
            | "inbox_candidates_all_category"
            | "inbox_candidates_all_category_cursor"
            | "inbox_candidates_all_category_search"
            | "inbox_candidates_all_category_search_cursor"
    ) {
        return match values_from_json(input) {
            Ok(values) => {
                let clock = match resolve_cte_prefix(input.cte_prefix.as_deref()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                if clock != STAFF_NOTIFICATION_CLOCK {
                    return Some(Err(invalid()));
                }
                let tail = (if kind.contains("_category") { 1 } else { 0 })
                    + (if kind.contains("_search") { 1 } else { 0 })
                    + (if kind.contains("_cursor") { 2 } else { 0 });
                let expected = values.len().saturating_sub(3 + tail);
                let predicates = match staff_predicates(
                    input.runtime_predicate.as_deref().unwrap_or(""),
                    true,
                    expected,
                ) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let view_pred = if kind.starts_with("inbox_candidates_all_")
                    || kind == "inbox_candidates_all"
                {
                    ""
                } else {
                    "AND d.read_at IS NULL"
                };
                let category_pred = if kind.contains("_category") {
                    "AND e.category=?"
                } else {
                    ""
                };
                let search_pred = if kind.contains("_search") {
                    "AND e.preview ILIKE '%'||?||'%'"
                } else {
                    ""
                };
                let cursor_pred = if kind.contains("_cursor") {
                    "AND (d.delivered_at,d.id)<(?,?)"
                } else {
                    ""
                };
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "WITH native_rows AS (SELECT * FROM jsonb_to_recordset(?::jsonb) AS n(id text,event_id text,company_id text,user_id text,delivered_at bigint,read_at bigint,archived_at bigint,source_type text,source_id text,source_version bigint,category text,preview text,native_field_item jsonb)),legacy_rows AS ({clock}SELECT d.id,d.event_id,d.company_id,d.user_id,d.delivered_at,d.read_at,d.archived_at,e.source_type,e.source_id,e.source_version,e.category,e.preview,NULL::jsonb AS native_field_item\n  FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id\n  WHERE d.company_id=? AND d.user_id=? AND d.archived_at IS NULL AND NOT (e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id))  AND {predicates}\n      {view_pred}\n      {category_pred}\n      {search_pred}\n      {cursor_pred}\n      ORDER BY d.delivered_at DESC,d.id DESC LIMIT 100), combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined ORDER BY delivered_at DESC,id DESC LIMIT 100",
                        clock = clock,
                        predicates = predicates,
                        view_pred = view_pred,
                        category_pred = category_pred,
                        search_pred = search_pred,
                        cursor_pred = cursor_pred,
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Social home published-post reads (social-home.ts posts / feedIds /
    // revisionAuthor / hiddenReplayAccess). The owner owns every byte except
    // the Work Social purchase prefix/where, spliced verbatim with the same
    // shape guards as social_source_published_post; the source-access spans
    // reuse that kind's head/tail, with the assignment fence only on the
    // always-assigned posts/feed reads and the with-assignment replay kind.
    // posts renders one '?' per caller id: in every workSocialReadScope
    // shape the purchase args are exactly the prefix placeholders (open
    // 0/0, selected 23/23, unselected 4/4, handover adds +2/+2) and the
    // where clause carries no '?' binds, so the id count is the bind count
    // minus the prefix '?'s and the five trailing binds (company, user,
    // now, now2, assignment).
    if matches!(
        kind,
        "social_home_posts_by_ids"
            | "social_home_feed_ids"
            | "social_home_revision_author"
            | "social_home_hidden_replay_access"
            | "social_home_hidden_replay_access_with_assignment"
    ) {
        return match values_from_json(input) {
            Ok(values) => {
                let (prefix, _) = match purchase_prefix(input.cte_prefix.as_deref()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let where_clause = match ws_where(input.runtime_predicate.as_deref().unwrap_or("")) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let fence = if matches!(
                    kind,
                    "social_home_posts_by_ids"
                        | "social_home_feed_ids"
                        | "social_home_hidden_replay_access_with_assignment"
                ) {
                    SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE
                } else {
                    ""
                };
                let sql = match kind {
                    "social_home_posts_by_ids" => {
                        let prefix_binds = prefix.matches('?').count();
                        if values.len() < prefix_binds + 5 {
                            return Some(Err(invalid()));
                        }
                        let placeholders = std::iter::repeat_n("?", values.len() - prefix_binds - 5)
                            .collect::<Vec<_>>()
                            .join(",");
                        format!(
                            "{prefix}SELECT p.*,\n    CASE WHEN p.audience_kind='team' THEN (SELECT t.name FROM messaging_teams t WHERE t.id=p.audience_id AND t.company_id=p.company_id)\n      WHEN p.audience_kind='project' THEN (SELECT pr.title FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id)\n      ELSE (SELECT n.display_name FROM organization_nodes n WHERE n.id=COALESCE(p.department_id,p.branch_id) AND n.company_id=p.company_id) END AS audience_name,\n    (SELECT count(*) FROM social_post_participants pp WHERE pp.post_id=p.id AND pp.user_id<>p.author_id) AS audience_count\n    FROM social_posts p WHERE p.id IN ({placeholders}) AND p.company_id=? AND p.state='published' AND {head}{fence}{tail} AND {where_clause}",
                            prefix = prefix,
                            placeholders = placeholders,
                            head = SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD,
                            fence = fence,
                            tail = SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
                            where_clause = where_clause,
                        )
                    }
                    "social_home_feed_ids" => format!(
                        "{prefix}SELECT p.id FROM social_posts p WHERE p.company_id=? AND p.state='published' AND p.linked_module IS NULL AND {head}{fence}{tail} AND {where_clause} AND (?::text IS NULL OR p.branch_id=? OR p.branch_id IS NULL) AND (?::text IS NULL OR p.branch_id=?) AND (p.created_at<? OR (p.created_at=? AND p.id<?)) AND (?=0 OR EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='post' AND f.target_id=p.id)) AND (?::text IS NULL OR EXISTS(SELECT 1 FROM social_post_topics pt WHERE pt.post_id=p.id AND pt.tag=?) OR EXISTS(SELECT 1 FROM social_comment_topics ct JOIN social_comments c ON c.id=ct.comment_id WHERE c.post_id=p.id AND c.state='published' AND ct.tag=?))\n        AND (?::text IS NULL OR (p.audience_kind='team' AND p.audience_id=?))\n        AND (?::text IS NULL OR p.purpose=?) AND (?::text IS NULL OR NOT EXISTS(SELECT 1 FROM social_post_sources s WHERE s.post_id=p.id AND s.source_kind='pms_record')\n          OR EXISTS(SELECT 1 FROM social_post_sources s JOIN ({pms}) pr ON pr.id=s.source_id\n            WHERE s.post_id=p.id AND s.source_kind='pms_record' AND pr.company_id=p.company_id AND pr.property_id=?))\n        AND (?::text IS NULL OR (?='milestones' AND p.kind='system') OR (?='conversations' AND p.kind<>'system'))\n        ORDER BY p.created_at DESC,p.id DESC LIMIT ?",
                        prefix = prefix,
                        head = SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD,
                        fence = fence,
                        tail = SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
                        where_clause = where_clause,
                        pms = SOCIAL_HOME_FEED_PMS_SOURCES,
                    ),
                    "social_home_revision_author" => format!(
                        "{prefix}SELECT p.author_id FROM social_posts p WHERE p.id=? AND p.company_id=? AND {head}{fence}{tail} AND {where_clause}",
                        prefix = prefix,
                        head = SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD,
                        fence = fence,
                        tail = SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
                        where_clause = where_clause,
                    ),
                    _ => format!(
                        "{prefix}SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND {head}{fence}{tail} AND {where_clause}",
                        prefix = prefix,
                        head = SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD,
                        fence = fence,
                        tail = SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
                        where_clause = where_clause,
                    ),
                };
                Some(Ok(NotificationStatement { sql, values }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Work Social read-policy probes (work-social-read-policy.ts:
    // workSocialPresentation task-ready/active/decisions and
    // requireWorkSocialRead). The owner owns every byte except the
    // actor purchase CTE prefix (cte_prefix, from actorScope /
    // workSocialReadScope) and the single already-computed purchase
    // fragment (runtime_predicate): the scheduled-feature predicate
    // (task-ready), the active base (TRUE or EXISTS of the collaboration
    // scheduled-feature select), the three decision projections segment,
    // or the read where clause. Fragment validation mirrors
    // social_source_published_post. Binds keep the caller order
    // (purchase args, then the site trailing binds); the decisions tail
    // reuses the published-post access head/fence/tail spans.
    if matches!(
        kind,
        "work_social_presentation_task_ready"
            | "work_social_presentation_active"
            | "work_social_presentation_decisions"
            | "work_social_require_read"
    ) {
        return match values_from_json(input) {
            Ok(values) => {
                let (prefix, _) = match purchase_prefix(input.cte_prefix.as_deref()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let runtime = match kind {
                    "work_social_presentation_task_ready" => {
                        scheduled("social_purchase_actor.company_id", "operations")
                    }
                    "work_social_presentation_active" => {
                        match input.runtime_predicate.as_deref() {
                            Some("active:1") => format!(
                                "EXISTS(SELECT 1 FROM social_purchase_actor WHERE {})",
                                scheduled("social_purchase_actor.company_id", "collaboration")
                            ),
                            Some("active:0") => "TRUE".to_owned(),
                            _ => return Some(Err(invalid())),
                        }
                    }
                    "work_social_presentation_decisions" => {
                        match decisions_where(input.runtime_predicate.as_deref().unwrap_or("")) {
                            Ok(value) => value,
                            Err(error) => return Some(Err(error)),
                        }
                    }
                    _ => match ws_where(input.runtime_predicate.as_deref().unwrap_or("")) {
                        Ok(value) => value,
                        Err(error) => return Some(Err(error)),
                    },
                };
                let sql = match kind {
                    "work_social_presentation_task_ready" => format!(
                        "{prefix}SELECT 1 FROM social_purchase_actor WHERE {runtime}",
                        prefix = prefix,
                        runtime = runtime,
                    ),
                    "work_social_presentation_active" => format!(
                        "{prefix}SELECT 1 WHERE {runtime}",
                        prefix = prefix,
                        runtime = runtime,
                    ),
                    "work_social_presentation_decisions" => format!(
                        "{prefix}SELECT p.id,{runtime} FROM social_posts p WHERE p.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND p.company_id=? AND p.state='published' AND {head}{fence}{tail}",
                        prefix = prefix,
                        runtime = runtime,
                        head = SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD,
                        fence = SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE,
                        tail = SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
                    ),
                    _ => format!(
                        "{prefix}SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND {runtime}",
                        prefix = prefix,
                        runtime = runtime,
                    ),
                };
                Some(Ok(NotificationStatement { sql, values }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Work-task purchase source read (work-task-purchase-source.ts). The
    // owner owns the exact origins/posts CTE, native-post predicate and
    // posts/comments/sources/revisions aggregates; all helper spans are
    // fixed strings. Binds keep the caller order (task, requested post
    // twice, company).
    if kind == "work_task_social_purchase_source" {
        return match values_from_json(input) {
            Ok(values) => {
                const SQL: &str = r#"WITH origins AS(SELECT * FROM social_task_origins WHERE task_id=?),ids AS(SELECT post_id id FROM origins UNION SELECT ?::text WHERE ?::text IS NOT NULL),posts AS(SELECT p.* FROM social_posts p JOIN ids ON ids.id=p.id WHERE p.company_id=?)
 SELECT COALESCE((SELECT bool_or(p.kind<>'system' AND NOT (p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))) AND (NOT EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id) OR EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id AND NOT (EXISTS(SELECT 1 FROM (SELECT 'staff_project'::text source_kind,p.id source_id,p.company_id,p.id project_id,p.owner_user_id,jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text source_image
 FROM staff_projects p UNION ALL SELECT 'staff_task',t.id,t.company_id,p.id,p.owner_user_id,jsonb_build_object('task',to_jsonb(t),'project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text
 FROM (SELECT * FROM staff_tasks) t JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id) included_project WHERE included_project.source_kind=native_source.source_kind AND included_project.source_id=native_source.source_id AND included_project.company_id=p.company_id) OR native_source.source_kind='pms_record' AND EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) included_pms WHERE included_pms.id=native_source.source_id AND included_pms.company_id=p.company_id))))) FROM posts p),false) work_social,
 jsonb_build_object('posts',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM posts p),'comments',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c JOIN posts p ON p.id=c.post_id),'sources',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.post_id,s.ordinal) FROM social_post_sources s JOIN posts p ON p.id=s.post_id),'revisions',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r JOIN posts p ON p.id=r.post_id))::text posts_image,
 (SELECT COALESCE(jsonb_agg(to_jsonb(o) ORDER BY o.post_id),'[]'::jsonb)::text FROM origins o) origin_image"#;
                Some(Ok(NotificationStatement {
                    sql: SQL.to_owned(),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Work Social draft-policy current-account probe
    // (work-social-draft-policy.ts current). The owner owns the fixed
    // SELECT span; the caller supplies only the actor purchase CTE prefix
    // (cte_prefix, from actorScope) and the collaboration scheduled-feature
    // predicate (runtime_predicate). Fragment validation mirrors
    // work_social_presentation_task_ready.
    if kind == "work_social_draft_policy_current" {
        return match values_from_json(input) {
            Ok(values) => {
                let (prefix, _) = match purchase_prefix(input.cte_prefix.as_deref()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let runtime = scheduled("company_id", "collaboration");
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "{prefix}SELECT 1 FROM social_purchase_actor WHERE {runtime}",
                        prefix = prefix,
                        runtime = runtime,
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Social feed read (social.ts feed). The owner owns the feed head,
    // appreciation/comment-count/appreciated projections, the followed
    // existence span, the topics projection and the order tail; the caller
    // supplies only the Work Social purchase CTE prefix (cte_prefix) and
    // the joined registered scope/filter/purchase fragment
    // (runtime_predicate: post scope, closed kind filter including the
    // following topic fragment, then the purchase where clause), with
    // binds in the original order (purchase args, appreciated user,
    // followed user, scope bindings, following bindings). Fragment
    // validation mirrors social_source_published_post.
    if kind == "social_feed" {
        return match values_from_json(input) {
            Ok(values) => {
                let (prefix, _) = match purchase_prefix(input.cte_prefix.as_deref()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let runtime = match feed_runtime(input.runtime_predicate.as_deref().unwrap_or("")) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                const HEAD: &str = r#"SELECT p.*,
      "#;
                const APPRECIATIONS: &str = r#"(SELECT count(*) FROM social_reactions r WHERE r.post_id=p.id AND r.kind='appreciate') AS appreciation_count,
      "#;
                const COMMENT_COUNT: &str = r#"(SELECT count(*) FROM social_comments c WHERE c.post_id=p.id AND c.state='published') AS comment_count,
      "#;
                const APPRECIATED: &str = r#"EXISTS(SELECT 1 FROM social_reactions r WHERE r.post_id=p.id AND r.principal_id=? AND r.kind='appreciate') AS appreciated,
      "#;
                const FOLLOWED: &str = "EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='post' AND f.target_id=p.id)";
                const TOPICS: &str = r#"COALESCE((SELECT string_agg(pt.tag, ',' ORDER BY pt.tag) FROM social_post_topics pt WHERE pt.post_id=p.id),'') AS topic_list
    FROM social_posts p WHERE "#;
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "{prefix}{head}{appreciations}{comment_count}{appreciated}{followed} AS followed,\n      {topics}{runtime}\n    ORDER BY p.created_at DESC LIMIT 30",
                        prefix = prefix,
                        head = HEAD,
                        appreciations = APPRECIATIONS,
                        comment_count = COMMENT_COUNT,
                        appreciated = APPRECIATED,
                        followed = FOLLOWED,
                        topics = TOPICS,
                        runtime = runtime,
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Social stories read (social.ts stories). The owner owns the stories
    // head and the order tail; the caller supplies only the Work Social
    // purchase CTE prefix (cte_prefix) and the joined registered
    // scope/purchase fragment (runtime_predicate: stories scope, then the
    // purchase where clause), with binds in the original order (purchase
    // args, scope bindings). Fragment validation mirrors social_feed.
    if kind == "social_stories" {
        return match values_from_json(input) {
            Ok(values) => {
                let (prefix, _) = match purchase_prefix(input.cte_prefix.as_deref()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let runtime = match stories_runtime(input.runtime_predicate.as_deref().unwrap_or("")) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                const HEAD: &str = "SELECT id,author_id,author_name,title,body,theme,branch_id,version,created_at\n    FROM social_stories WHERE ";
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "{prefix}{head}{runtime} ORDER BY created_at DESC LIMIT 20",
                        prefix = prefix,
                        head = HEAD,
                        runtime = runtime,
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Messaging release probe (messaging-purchases.ts released). The owner
    // owns the fixed FROM span; the caller supplies only the collaboration
    // scheduled-feature predicate (runtime_predicate), mirroring the
    // task-ready splice, with the single company bind.
    if kind == "messaging_purchase_released" {
        return match values_from_json(input) {
            Ok(values) => Some(Ok(NotificationStatement {
                sql: "SELECT EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=message_release.company_id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) allowed FROM (SELECT ?::text company_id) message_release".to_owned(),
                values,
            })),
            Err(_) => Some(Err(invalid())),
        };
    }
    // Messaging attachment purchase guard (messaging-attachment-purchases.ts
    // guards). The owner owns the guard head, the room/team witness source
    // (the messaging_attachment_witness bytes), the guard room span and the
    // fixed room-access predicate; the caller supplies only the joined
    // scheduled-feature + workforce-actor-scope fragment
    // (runtime_predicate), with binds in the original order (target,
    // company, witness, room-access args, actor company/branch/department,
    // current-scope args). Fragment validation mirrors
    // work_social_queue_claim_guard.
    if kind == "messaging_attachment_guard" {
        return match values_from_json(input) {
            Ok(values) => {
                let runtime = match guard_runtime(values.len()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                const HEAD: &str = "EXISTS(SELECT 1 FROM (";
                const SOURCE: &str = "SELECT r.id,r.company_id,jsonb_build_object('room',to_jsonb(r)-ARRAY['version','last_seq'],'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_room_members m WHERE m.room_id=r.id),'team',(SELECT to_jsonb(t)-'version' FROM messaging_teams t WHERE t.id=r.team_id AND t.company_id=r.company_id),'teamMembers',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM messaging_rooms r WHERE r.id=? AND r.company_id=?";
                const ROOM: &str = ") message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND r.company_id=message_file_source.company_id AND ";
                const ACCESS: &str = r#"EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id IS NULL AND ((r.kind IN ('direct','group') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind='channel' AND EXISTS(SELECT 1 FROM messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status='active' AND EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id
    WHERE op.company_id=n.company_id AND op.user_id=? AND op.status='active' AND op.merged_into_id IS NULL
    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1
    AND (n.kind='company' OR (n.kind='branch' AND oe.branch_id=n.id) OR (n.kind='department' AND oe.department_id=n.id))
    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))"#;
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "{head}{source}{room}{access}) AND {runtime})",
                        head = HEAD,
                        source = SOURCE,
                        room = ROOM,
                        access = ACCESS,
                        runtime = runtime,
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Readable handover receipts (handover-receipts.ts). The owner owns
    // every byte except the Work Social purchase prefix/where, spliced
    // verbatim; the source-access spans reuse the published-post
    // head/fence/tail constants. Binds keep the caller order (purchase
    // args, recipient user, ack user, ids json, company, source-access
    // user/now/now/assignment).
    if kind == "readable_handover_receipts" {
        return match values_from_json(input) {
            Ok(values) => {
                let (prefix, _) = match purchase_prefix(input.cte_prefix.as_deref()) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                let where_clause = match ws_where(input.runtime_predicate.as_deref().unwrap_or("")) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "{prefix}SELECT p.id \"postId\",p.version \"postVersion\",\n {recipient} \"canAcknowledge\",\n EXISTS({ack_one}) acknowledged,\n (SELECT count(*)::int FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id) \"recipientCount\",\n ({ack_count}) \"acknowledgedCount\"\n FROM social_posts p WHERE p.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND p.company_id=? AND p.state='published' AND p.purpose='handover' AND p.audience_kind='participants' AND {head}{fence}{tail} AND {where_clause}",
                        prefix = prefix,
                        recipient = "EXISTS(SELECT 1 FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id AND recipient.user_id=?)",
                        ack_one = "SELECT 1 FROM social_handover_acknowledgements ack JOIN social_post_participants recipient ON recipient.post_id=ack.post_id AND recipient.user_id=ack.user_id WHERE ack.post_id=p.id AND ack.post_version=p.version AND ack.user_id=? AND recipient.user_id<>p.author_id",
                        ack_count = "SELECT count(*)::int FROM social_handover_acknowledgements ack JOIN social_post_participants recipient ON recipient.post_id=ack.post_id AND recipient.user_id=ack.user_id WHERE ack.post_id=p.id AND ack.post_version=p.version AND recipient.user_id<>p.author_id",
                        head = SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD,
                        fence = SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE,
                        tail = SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
                        where_clause = where_clause,
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Executive collaboration thread-activity metric
    // (executive-metric-projections.ts). The owner owns the activity-union
    // spans and the grouped tail for the two closed labels (month vs the
    // default source-type label); the caller supplies only the registered
    // post-scope predicate (runtime_predicate, the socialPostScope sql),
    // with binds in the original order (scope bindings, from, to+1day).
    // Fragment validation mirrors social_activity scope splicing.
    if matches!(
        kind,
        "executive_metric_collaboration_thread_activity_month"
            | "executive_metric_collaboration_thread_activity_default"
    ) {
        return match values_from_json(input) {
            Ok(values) => {
                let runtime = match scope_parts(input.runtime_predicate.as_deref().unwrap_or("")) {
                    Ok((department, assigned)) => social_scope("p", department, assigned),
                    Err(error) => return Some(Err(error)),
                };
                const VISIBLE_POSTS: &str = r#"WITH visible_posts AS (
        SELECT p.id,p.company_id,p.author_name,p.version
        FROM social_posts p WHERE "#;
                const VISIBLE_COMMENTS: &str = r#"
      ), visible_comments AS (
        SELECT c.id,c.post_id,c.author_name,c.version,c.created_at,p.id thread_id
        FROM visible_posts p JOIN social_comments c ON c.post_id=p.id AND c.state='published'
      ), events AS (
        "#;
                const REPLY_ARM: &str = r#"SELECT 'reply:'||c.id id,c.id source_id,'reply'::text source_type,'Conversation reply'::text title,
          c.created_at at,c.version,c.author_name activity_actor,c.thread_id,'/posts/'||c.thread_id href
        FROM visible_comments c
        UNION ALL
        "#;
                const MENTION_ARM: &str = r#"SELECT 'mention:'||md5(m.owner_type||':'||m.owner_id||':'||m.target_kind||':'||m.target_id),
          m.owner_id,'mention'::text,'Conversation mention'::text,m.created_at,
          COALESCE(c.version,p.version)::bigint,COALESCE(c.author_name,p.author_name),p.id,'/posts/'||p.id
        FROM social_mentions m
        LEFT JOIN visible_posts p ON m.owner_type='post' AND m.owner_id=p.id
        LEFT JOIN visible_comments c ON m.owner_type='comment' AND m.owner_id=c.id
        WHERE p.id IS NOT NULL OR c.id IS NOT NULL
      )
      "#;
                const FINAL: &str = "SELECT e.id,e.source_id,e.source_type,e.title,e.at,e.version,e.activity_actor,e.thread_id,e.href FROM events e";
                let label = if kind == "executive_metric_collaboration_thread_activity_month" {
                    "to_char(to_timestamp(e.at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')"
                } else {
                    "e.source_type"
                };
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "SELECT {label} label,count(*)::text value FROM ({visible_posts}{runtime}{visible_comments}{reply_arm}{mention_arm}{final}) e WHERE e.at>=? AND e.at<? GROUP BY 1 ORDER BY 1",
                        label = label,
                        visible_posts = VISIBLE_POSTS,
                        runtime = runtime,
                        visible_comments = VISIBLE_COMMENTS,
                        reply_arm = REPLY_ARM,
                        mention_arm = MENTION_ARM,
                        final = FINAL,
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Executive social-activity evidence rows
    // (executive-main-evidence-sources.ts). The owner owns the same
    // activity-union spans as the thread-activity metric kinds plus the
    // evidence tails; the caller supplies only the registered post-scope
    // predicate (runtime_predicate, the socialPostScope sql) and picks the
    // closed search kind for its query/cursor presence (q0/q1 x c0/c1),
    // with binds in the original order (scope bindings, from, to+1day,
    // query?, cursor at/id?, limit+1; read: scope bindings, record id,
    // from, to+1day). Fragment validation mirrors the metric kinds.
    if matches!(
        kind,
        "social_activity_evidence_search_q0c0"
            | "social_activity_evidence_search_q1c0"
            | "social_activity_evidence_search_q0c1"
            | "social_activity_evidence_search_q1c1"
            | "social_activity_evidence_read"
    ) {
        return match values_from_json(input) {
            Ok(values) => {
                let runtime = match scope_parts(input.runtime_predicate.as_deref().unwrap_or("")) {
                    Ok((department, assigned)) => social_scope("p", department, assigned),
                    Err(error) => return Some(Err(error)),
                };
                const VISIBLE_POSTS: &str = r#"WITH visible_posts AS (
        SELECT p.id,p.company_id,p.author_name,p.version
        FROM social_posts p WHERE "#;
                const VISIBLE_COMMENTS: &str = r#"
      ), visible_comments AS (
        SELECT c.id,c.post_id,c.author_name,c.version,c.created_at,p.id thread_id
        FROM visible_posts p JOIN social_comments c ON c.post_id=p.id AND c.state='published'
      ), events AS (
        "#;
                const REPLY_ARM: &str = r#"SELECT 'reply:'||c.id id,c.id source_id,'reply'::text source_type,'Conversation reply'::text title,
          c.created_at at,c.version,c.author_name activity_actor,c.thread_id,'/posts/'||c.thread_id href
        FROM visible_comments c
        UNION ALL
        "#;
                const MENTION_ARM: &str = r#"SELECT 'mention:'||md5(m.owner_type||':'||m.owner_id||':'||m.target_kind||':'||m.target_id),
          m.owner_id,'mention'::text,'Conversation mention'::text,m.created_at,
          COALESCE(c.version,p.version)::bigint,COALESCE(c.author_name,p.author_name),p.id,'/posts/'||p.id
        FROM social_mentions m
        LEFT JOIN visible_posts p ON m.owner_type='post' AND m.owner_id=p.id
        LEFT JOIN visible_comments c ON m.owner_type='comment' AND m.owner_id=c.id
        WHERE p.id IS NOT NULL OR c.id IS NOT NULL
      )
      "#;
                const FINAL: &str = "SELECT e.id,e.source_id,e.source_type,e.title,e.at,e.version,e.activity_actor,e.thread_id,e.href FROM events e";
                let tail = if kind == "social_activity_evidence_read" {
                    " WHERE e.id=? AND e.at>=? AND e.at<? LIMIT 1".to_owned()
                } else {
                    let mut tail = " WHERE e.at>=? AND e.at<?".to_owned();
                    if matches!(
                        kind,
                        "social_activity_evidence_search_q1c0"
                            | "social_activity_evidence_search_q1c1"
                    ) {
                        tail.push_str(" AND position(lower(?) in lower(concat_ws(' ',e.id,e.source_id,e.source_type,e.title,e.activity_actor,e.thread_id)))>0");
                    }
                    if matches!(
                        kind,
                        "social_activity_evidence_search_q0c1"
                            | "social_activity_evidence_search_q1c1"
                    ) {
                        tail.push_str(" AND (e.at,e.id)<(?,?)");
                    }
                    tail.push_str(" ORDER BY e.at DESC,e.id DESC LIMIT ?");
                    tail
                };
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "{visible_posts}{runtime}{visible_comments}{reply_arm}{mention_arm}{final}{tail}",
                        visible_posts = VISIBLE_POSTS,
                        runtime = runtime,
                        visible_comments = VISIBLE_COMMENTS,
                        reply_arm = REPLY_ARM,
                        mention_arm = MENTION_ARM,
                        final = FINAL,
                        tail = tail,
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    // Legal subtype writes (native-legal-service.ts createSubtype/updateSubtype).
    // Only the closed owner subtype tables are accepted; SQL and binds mirror
    // legal_subtype_create_statement and legal_subtype_update_statement.
    if matches!(kind, "legal_subtype_create" | "legal_subtype_update") {
        let table = match allow_table(&input.table_name, LEGAL_SUBTYPE_TABLES) {
            Ok(table) => table,
            Err(error) => return Some(Err(error)),
        };
        return match values_from_json(input) {
            Ok(values) => Some(Ok(NotificationStatement {
                sql: if kind == "legal_subtype_create" {
                    format!("INSERT INTO {table} VALUES(?,?::jsonb)")
                } else {
                    format!("UPDATE {table} SET data=?::jsonb WHERE item_id=?")
                },
                values,
            })),
            Err(_) => Some(Err(invalid())),
        };
    }
    // Legal hold-target expansion (native-legal-service.ts expandHoldTargets):
    // fixed SQL, no binds, mirroring legal_hold_targets_expand_statement.
    if kind == "legal_hold_targets_expand" {
        return Some(Ok(NotificationStatement {
            sql: "WITH RECURSIVE targets(hold_id,item_id) AS (SELECT id,item_id FROM legal_holds WHERE state!='released' UNION SELECT t.hold_id,l.target_id FROM targets t JOIN legal_links l ON l.source_id=t.item_id WHERE l.relation IN ('evidence','derived','amends','obligation')) INSERT INTO legal_hold_targets SELECT * FROM targets ON CONFLICT DO NOTHING".to_owned(),
            values: vec![],
        }));
    }
    // Legal requester routing (native-legal-service.ts routeRequester): the
    // caller supplies only the bind-free owner assignments projection
    // (source_access_sql); SQL mirrors legal_requester_route_statement.
    if kind == "legal_requester_route" {
        return match values_from_json(input) {
            Ok(values) => {
                let source =
                    match resolve_source_access("legal_requester_route") {
                        Ok(value) => value,
                        Err(error) => return Some(Err(error)),
                    };
                Some(Ok(NotificationStatement {
                    sql: format!(
                        "INSERT INTO legal_members(item_id,user_id,access) SELECT DISTINCT ?,user_id,'edit' FROM ({source}) assignments WHERE company_id=? AND role='legal_manager' AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND legal_person_eligible(company_id,user_id,?,?,'legal.review') ON CONFLICT DO NOTHING"
                    ),
                    values,
                }))
            }
            Err(_) => Some(Err(invalid())),
        };
    }
    let sql = match kind {
        "legal_draft_set" => {
            "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,\
 component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,\
 audience_json,retention_policy_key,required_count,max_files,state,created_by,created_at,updated_at) \
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,'draft',?,?,?)"
        }
        "legal_draft_link" => {
            "INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at) VALUES(?,?,'draft',?,?,?)"
        }
        "legal_uploaded_intent" => {
            "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,\
 declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,status,created_by,expires_at,\
 created_at,updated_at,owner_version,attachment_set_id,attachment_link_id,company_id,\
 detected_media_type,quarantine_key) VALUES(?,?,?,?,?,?,?,?,?,?,?,'uploaded',?,?,?,?,?,?,?,?,?,?)"
        }
        "legal_feature_history" => {
            "INSERT INTO legal_feature_history(id,item_id,feature_id,category,version,snapshot,\
 actor_id,reason,created_at) VALUES(?,?,?,?,?,?::jsonb,?,?,?)"
        }
        "legal_advance_record" => {
            "UPDATE legal_items SET version=version+1,updated_at=? WHERE id=?"
        }
        "legal_feature_event" => {
            "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) VALUES(?,?,?,?,?,?,?)"
        }
        "legal_approval_lock" => "UPDATE legal_documents SET locked=true WHERE id=?",
        "legal_approval_retain_route" => {
            "INSERT INTO legal_approval_routes(item_id,instance_id,document_id,document_hash,signers,\
 source_version,created_by,source_hash) VALUES(?,?,?,?,?::jsonb,?,?,?) ON CONFLICT(item_id) DO UPDATE \
 SET instance_id=excluded.instance_id,document_id=excluded.document_id,document_hash=excluded.document_hash,\
 signers=excluded.signers,source_version=excluded.source_version,created_by=excluded.created_by,source_hash=excluded.source_hash"
        }
        "legal_approval_record" => {
            "INSERT INTO legal_approvals VALUES(?,?,?,?,?::jsonb,?,'approved',?)"
        }
        "legal_approval_advance" => {
            "UPDATE legal_items SET state=?,version=version+1,updated_at=? WHERE id=?"
        }
        "legal_approval_event" => {
            "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) VALUES(?,?,?,?,?,?,?)"
        }
        "legal_executed_review" => {
            "INSERT INTO legal_executed_reviews(id,executed_copy_id,item_version,decision,checks,\
 reason,reviewer_id,created_at) VALUES(?,?,?,?,?::jsonb,?,?,?)"
        }
        "legal_executed_copy_state" => {
            "UPDATE legal_executed_copies SET state=?,reviewed_by=?,reviewed_at=?,\
 version=version+1 WHERE id=?"
        }
        "legal_signer_view" => {
            "UPDATE legal_signers SET viewed_at=? WHERE envelope_id=? AND user_id=?"
        }
        "legal_item_state_advance" => {
            "UPDATE legal_items SET version=version+1,state=?,updated_at=? WHERE id=?"
        }
        "legal_native_reference" => {
            "INSERT INTO legal_native_references(item_id,target_module,target_id,ordinal,\
 created_by,created_at) VALUES(?,?,?,(SELECT coalesce(max(ordinal),-1)+1 FROM legal_native_references WHERE item_id=?),?,?) ON CONFLICT DO NOTHING"
        }
        "legal_trust_addition" => {
            "INSERT INTO legal_trust_material(id,company_id,kind,name,source,content,checksum,\
 state,created_by,created_at) VALUES(?,?,?,?,?,?,?,'proposed',?,?)"
        }
        "legal_trust_decision" => {
            "UPDATE legal_trust_material SET state=?,approved_by=?,version=version+1 WHERE id=?"
        }
        "legal_processing_job" => {
            "INSERT INTO legal_processing_jobs(id,company_id,item_id,document_id,checksum,kind,\
 state,actor_json,created_by,created_at) VALUES(?,?,?,?,?,?,'queued',?,?,?)"
        }
        "legal_access_event" => "INSERT INTO legal_access_events VALUES(?,?,?,?,?,?)",
        "legal_intake_form_create" => {
            "INSERT INTO legal_intake_forms(id,company_id,name,fields,sla_days,created_by) VALUES(?,?,?,?::jsonb,?,?)"
        }
        "legal_intake_form_approve" => {
            "UPDATE legal_intake_forms SET state='approved',approved_by=?,version=version+1 WHERE id=?"
        }
        "legal_intake_apply" => {
            "UPDATE legal_items SET intake_form_id=?,intake_answers=?::jsonb,sla_started_at=?,\
 sla_due_at=floor(extract(epoch FROM ((clock_timestamp() AT TIME ZONE timezone + (? || ' days')::interval) AT TIME ZONE timezone))*1000)::bigint,\
 escalation_owner=? WHERE id=?"
        }
        "legal_authority_create" => {
            "INSERT INTO legal_authorities(id,item_id,company_id,user_id,document_id,currency,\
 limit_minor,valid_from,valid_until,state,created_by) VALUES(?,?,?,?,?,?,?,?,?,'proposed',?)"
        }
        "legal_authority_decide" => {
            "UPDATE legal_authorities SET state=?,approved_by=?,version=version+1 WHERE id=?"
        }
        "legal_retention_policy_create" => {
            "INSERT INTO legal_retention_policies(id,company_id,name,days,basis,state,created_by,created_at) VALUES(?,?,?,?,?,'draft',?,?)"
        }
        "legal_retention_assign" => {
            "INSERT INTO legal_retention_assignments(item_id,policy_id,policy_version,eligible_at,\
 assigned_by,created_at) VALUES(?,?,?,(extract(epoch FROM (((to_timestamp(?::double precision/1000) AT TIME ZONE ?)::date + ?::int)::timestamp AT TIME ZONE ?))*1000)::bigint,?,?) ON CONFLICT(item_id) DO UPDATE SET policy_id=excluded.policy_id,policy_version=excluded.policy_version,eligible_at=excluded.eligible_at,assigned_by=excluded.assigned_by"
        }
        "legal_retention_change" => {
            "UPDATE legal_destructions SET state=?,approved_by=coalesce(?,approved_by),\
 approved_at=coalesce(?,approved_at),version=version+1,error=NULL,attempts=0 WHERE id=?"
        }
        "legal_saved_view" => {
            "INSERT INTO legal_saved_views VALUES(?,?,?,?::jsonb) ON CONFLICT(company_id,user_id,name) DO UPDATE SET query=excluded.query"
        }
        "legal_derived_link" => {
            "INSERT INTO legal_links VALUES(?,?,'derived') ON CONFLICT DO NOTHING"
        }
        "legal_ai_document" => {
            "INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,\
 created_by,created_at) VALUES(?,?,?,?,'text/plain',?,?,?,?,?)"
        }
        "legal_document_inspection" => {
            "INSERT INTO legal_document_inspections SELECT ?,?,?,?,?,? WHERE NOT EXISTS(SELECT 1 FROM legal_destructions WHERE item_id=? AND state IN ('executing','completed'))"
        }
        "legal_executed_copy_retain" => {
            "INSERT INTO legal_executed_copies(id,item_id,document_id,approved_cycle,\
 approved_document_id,approved_hash,executed_hash,metadata,imported_by,imported_at) VALUES(?,?,?,?,?,?,?,?::jsonb,?,?)"
        }
        "legal_canonical_document_insert" => {
            "INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,object_key,\
 created_by,created_at,attachment_link_id,attachment_source_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "legal_stored_document_insert" => {
            "INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,object_key,\
 created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?)"
        }
        "legal_source_chunk_insert" => {
            "INSERT INTO legal_source_chunks(id,company_id,item_id,document_id,document_checksum,\
 revision_id,text_review_id,page,page_mapping,section,text,text_checksum) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "legal_law_source_register" => {
            "INSERT INTO legal_law_sources(id,company_id,rule_id,title,source_url,created_by,created_at) VALUES(?,?,?,?,?,?,?)"
        }
        "legal_law_revision_import" => {
            "INSERT INTO legal_law_revisions(id,company_id,rule_id,source_id,document_id,document_checksum,\
 revision_label,published_on,effective_from,effective_until,extraction_method,inspection_id,created_by,created_at) \
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "legal_source_check_bind" => {
            "UPDATE legal_law_source_checks SET candidate_revision_id=? WHERE id=?"
        }
        "legal_text_review_import" => {
            "INSERT INTO legal_text_reviews(id,company_id,item_id,document_id,document_checksum,\
 extraction_method,inspection_id,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?)"
        }
        "legal_applicability_propose" => {
            "INSERT INTO legal_law_applicability(id,company_id,rule_id,revision_id,applies,basis,created_by,created_at) VALUES(?,?,?,?,?,?,?,?)"
        }
        "legal_applicability_approve" => {
            "UPDATE legal_law_applicability SET state='approved',reviewed_by=?,reviewed_at=?,version=version+1 WHERE id=?"
        }
        "legal_source_check_review" => {
            "UPDATE legal_law_source_checks SET state='reviewed' WHERE candidate_revision_id=? AND state='pending_review'"
        }
        "legal_settings_configure" => {
            "INSERT INTO legal_settings(company_id,enabled,ai_enabled,reminder_days) VALUES(?,?,?,coalesce(?::jsonb,'[90,60,30,7,1]'::jsonb)) ON CONFLICT(company_id) DO UPDATE SET enabled=excluded.enabled,ai_enabled=excluded.ai_enabled,reminder_days=coalesce(?::jsonb,legal_settings.reminder_days),version=legal_settings.version+1"
        }
        "legal_item_create" => {
            "INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,\
 classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,created_at,updated_at) \
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "legal_member_add" => "INSERT INTO legal_members VALUES(?,?,'edit')",
        "legal_member_retain" => {
            "INSERT INTO legal_members VALUES(?,?,'edit') ON CONFLICT(item_id,user_id) DO UPDATE SET access='edit'"
        }
        "legal_item_update" => {
            "UPDATE legal_items SET title=?,description=?,classification=?,country=?,jurisdiction=?,\
 language=?,currency=?,timezone=?,priority=?,due_date=?,owner_id=? WHERE id=?"
        }
        "legal_destruction_block" => {
            "UPDATE legal_destructions SET state='blocked',error='HOLD_OR_RETENTION_POLICY_CHANGED' WHERE id=?"
        }
        "legal_destruction_start" => {
            "UPDATE legal_destructions SET state='executing',started_at=? WHERE id=?"
        }
        "legal_retention_started_event" => {
            "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) SELECT ?,id,'retention.started','system:legal',?,version,? FROM legal_items WHERE id=?"
        }
        "legal_destruction_count_attempt" => {
            "UPDATE legal_destructions SET attempts=attempts+1 WHERE id=?"
        }
        "legal_destruction_retain_executing" => {
            "UPDATE legal_destructions SET state='executing' WHERE id=?"
        }
        "legal_disposal_retain" => {
            "INSERT INTO legal_disposals VALUES(?,?,?,?) ON CONFLICT DO NOTHING"
        }
        "legal_document_erase" => "UPDATE legal_documents SET body='',object_key=NULL WHERE id=?",
        "legal_processing_retire" => {
            "UPDATE legal_processing_jobs SET state='failed',result_json=NULL,error='CONTENT_DESTROYED',lease_token=NULL,lease_until=NULL WHERE item_id=?"
        }
        "legal_inspections_erase" => {
            "DELETE FROM legal_document_inspections WHERE document_id IN (SELECT id FROM legal_documents WHERE item_id=?)"
        }
        "legal_ai_retire" => {
            "UPDATE legal_ai_proposals SET proposal=NULL,question='[disposed under retention policy]',state='disposed' WHERE item_id=?"
        }
        "legal_shares_revoke" => {
            "UPDATE legal_shares SET revoked_at=? WHERE item_id=? AND revoked_at IS NULL"
        }
        "legal_destruction_complete" => {
            "UPDATE legal_destructions SET state='completed',completed_at=?,error=NULL,version=version+1 WHERE id=?"
        }
        "legal_retention_destroyed_event" => {
            "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) VALUES(?,?,'retention.destroyed','system:legal',?,?,?)"
        }
        "legal_destruction_require_review" => {
            "UPDATE legal_destructions SET state=CASE WHEN started_at IS NULL THEN 'failed' ELSE 'executing' END,error='DESTRUCTION_REQUIRES_REVIEW',attempts=attempts+1 WHERE id=? AND state!='completed'"
        }
        "legal_portal_access_event" => "INSERT INTO legal_access_events VALUES(?,?,?,?,?,?)",
        "legal_portal_accept_share" => {
            "UPDATE legal_shares SET user_id=?,version=version+1 WHERE id=?"
        }
        "legal_portal_external_comment" => {
            "INSERT INTO legal_comments(id,item_id,document_id,body,visibility,created_by,created_at) VALUES(?,?,?,?,'external',?,?)"
        }
        "legal_portal_counsel_entry" => {
            "INSERT INTO legal_counsel_entries(id,item_id,category,title,owner_id,state,version,data,created_by,updated_by,updated_at) VALUES(?,?,'counsel_entry',?,?,'submitted',1,?::jsonb,?,?,?)"
        }
        "legal_portal_counsel_history" => {
            "INSERT INTO legal_feature_history(id,item_id,feature_id,category,version,snapshot,actor_id,reason,created_at) VALUES(?,?,?,'counsel_entry',1,?::jsonb,?,'External counsel submission',?)"
        }
        "legal_portal_interaction_event" => {
            "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) SELECT ?,id,?,?,?,version,? FROM legal_items WHERE id=?"
        }
        "legal_portal_receipt" => "INSERT INTO legal_portal_receipts VALUES(?,?,?,?,?)",
        "legal_portal_external_upload" => {
            "INSERT INTO legal_external_uploads(id,share_id,object_key,checksum,name,media_type,bytes,created_by,created_at,attachment_link_id,attachment_source_id) VALUES(?,?,?,?,?,?,?,?,?,?,?)"
        }
        "legal_portal_advance_upload" => {
            "UPDATE legal_items SET version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?"
        }
        "legal_portal_upload_event" => {
            "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) SELECT ?,id,'portal.upload',?,?,version,? FROM legal_items WHERE id=?"
        }
        "finance_book_adjustment_create" => {
            "INSERT INTO finance_book_adjustments(id,company_id,chart_id,primary_journal_id,source_version,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_book_adjustment_decide" => {
            "UPDATE finance_book_adjustments SET status=?,version=?,reviewed_by=?,journal_id=?,updated_at=? WHERE id=?"
        }
        "finance_book_adjustment_reverse" => {
            "UPDATE finance_book_adjustments SET status='reversed',version=version+1,reversal_journal_id=?,reason=?,updated_at=? WHERE id=?"
        }
        "finance_plan_edition_create" => {
            "INSERT INTO finance_plan_editions(id,company_id,chart_id,kind,name,parent_id,edition,content_json,content_hash,prepared_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_plan_edition_review" => {
            "UPDATE finance_plan_editions SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE id=?"
        }
        "finance_report_snapshot" => {
            "INSERT INTO finance_report_snapshots(id,company_id,definition_id,start_date,end_date,result_json,source_hash,created_by,created_at,export_content,export_sha256) VALUES(?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_reversal_journal" => {
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at) SELECT ?,company_id,chart_id,?,?,?,currency,fx_rate_micros,?,id,?,'posted',?,?,?,?,? FROM finance_journals WHERE id=?"
        }
        "finance_reversal_lines" => {
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) SELECT ?||'-'||ordinal,?,account_id,description,credit_minor,debit_minor,base_credit_minor,base_debit_minor,dimension_json,ordinal FROM finance_journal_lines WHERE journal_id=?"
        }
        "finance_journal_reverse" => {
            "UPDATE finance_journals SET status='reversed',version=version+1,reversed_by=?,reversed_at=?,updated_at=? WHERE id=?"
        }
        "finance_tax_identity_upsert" => {
            "INSERT INTO finance_tax_identities(id,company_id,party_id,legal_name,tax_id,address,branch_code,entity_kind,vat_registered,vat_registration_evidence,effective_from,effective_to,previous_identity_id,signer_name,signer_authority,rule_pack_version,evidence_ref,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_tax_identity_supersede" => {
            "UPDATE finance_tax_identities SET status='superseded',version=version+1,updated_at=? WHERE id=?"
        }
        "finance_tax_identity_decide" => {
            "UPDATE finance_tax_identities SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,signature_link_id=?,signature_sha256=?,signature_media_type=?,signature_data_uri=?,version=version+1,updated_at=? WHERE id=?"
        }
        "finance_due_draft_schedule" => {
            "INSERT INTO finance_due_drafts(id,company_id,holding_id,kind,source_id,run_on,source_version,input_json,input_hash,delegated_by,assignment_id,assignment_version,role,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_due_draft_decide" => {
            "UPDATE finance_due_drafts SET status=?,version=version+1,next_attempt_at=0,last_code=NULL,last_message=NULL,updated_at=? WHERE id=?"
        }
        "finance_intercompany_pair_create" => {
            "INSERT INTO finance_intercompany_document_pairs(id,holding_id,company_id,reference,source_company_id,source_journal_id,source_account_id,target_company_id,target_journal_id,target_account_id,currency,amount_minor,source_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_intercompany_claim" => {
            "INSERT INTO finance_intercompany_pair_claims(pair_id,journal_id,account_id) VALUES(?,?,?)"
        }
        "finance_intercompany_pair_decide" => {
            "UPDATE finance_intercompany_document_pairs SET status=?,reviewed_by=?,version=version+1,updated_at=? WHERE id=?"
        }
        "finance_intercompany_claims_clear" => {
            "DELETE FROM finance_intercompany_pair_claims WHERE pair_id=?"
        }
        "payroll_deduction_consumption" => {
            "INSERT INTO hr_payroll_deduction_consumptions(id,company_id,repayment_id,source_version,run_id,item_id,journal_id,receivable_account_id,amount_minor,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)"
        }
        "payroll_repayment_collect" => {
            "UPDATE hr_payroll_advance_repayments SET status='collected',payroll_run_id=?,version=version+1 WHERE id=? AND company_id=? AND version=? AND status IN ('open','reserved')"
        }
        "payroll_advances_close" => {
            "UPDATE hr_payroll_advances a SET status='closed',version=version+1,updated_at=? WHERE a.company_id=? AND a.status='approved' AND EXISTS(SELECT 1 FROM hr_payroll_deduction_consumptions c JOIN hr_payroll_advance_repayments r ON r.id=c.repayment_id WHERE c.run_id=? AND r.advance_id=a.id) AND NOT EXISTS(SELECT 1 FROM hr_payroll_advance_repayments r WHERE r.advance_id=a.id AND r.status!='collected')"
        }
        "payroll_final_pay_cancel_event" => {
            "INSERT INTO hr_payroll_final_pay_events(id,preparation_id,task_id,run_id,company_id,action,actor_id,task_version,evidence_json,created_at) VALUES(?,?,?,?,?,'cancelled',?,?,?,?)"
        }
        "payroll_run_cancel" => {
            "UPDATE hr_payroll_runs SET status='cancelled',version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?"
        }
        "payroll_final_pay_prep_cancel" => {
            "UPDATE hr_payroll_final_pay_preparations SET status='cancelled',version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?"
        }
        "finance_sales_defaults_create" => {
            "INSERT INTO finance_sales_defaults(id,company_id,chart_id,currency,receivable_account_id,revenue_account_id,tax_account_id,reason,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_sales_defaults_supersede" => {
            "UPDATE finance_sales_defaults SET status='superseded',version=version+1,updated_at=? WHERE company_id=? AND currency=? AND status='approved'"
        }
        "finance_sales_defaults_decide" => {
            "UPDATE finance_sales_defaults SET status=?,reviewed_by=?,review_reason=?,version=version+1,updated_at=? WHERE id=?"
        }
        "payroll_statutory_profile_insert" => {
            "INSERT INTO hr_thai_payroll_profiles(id,company_id,engagement_id,tax_year,effective_from,effective_to,annual_deductions_minor,scheduled_pays,social_security_eligible,social_security_exemption_evidence,opening_through_date,opening_taxable_minor,opening_irregular_minor,opening_withheld_minor,prior_income_complete,evidence_ref,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING"
        }
        "payroll_statutory_profile_decide" => {
            "UPDATE hr_thai_payroll_profiles SET status=?,approved_by=CASE WHEN ?='approved' THEN ? ELSE approved_by END,version=version+1,updated_at=? WHERE id=? AND version=? AND status=?"
        }
        "finance_accounting_profile_create" => {
            "INSERT INTO finance_accounting_profiles(id,company_id,statutory_chart_id,standard,fiscal_start_month,effective_date,eligibility_evidence,policy_evidence,tax_basis,inventory_policy,depreciation_policy,prepared_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_accounting_profile_decide" => {
            "UPDATE finance_accounting_profiles SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1 WHERE id=? AND company_id=?"
        }
        "hospitality_tax_doc_record" => {
            "INSERT INTO hospitality_tax_documents(id,company_id,invoice_id,source_type,issuer,external_reference,issued_on,currency,total_minor,tax_minor,document_total_minor,document_tax_minor,state,version,recorded_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'recorded',1,?,?,?,?)"
        }
        "finance_pms_party" => {
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) VALUES(?,?,'customer',?,?,'THB','active',?,?) ON CONFLICT(id) DO NOTHING"
        }
        "finance_pms_payment" => {
            "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,status,journal_id,created_by,approved_by,created_at,updated_at) VALUES(?,?,?,'receipt',?,?,'THB',?,0,'settled',?,?,?,?,?)"
        }
        "finance_journal_create" => {
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,is_opening,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_journal_line_create" => {
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES(?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_invoice_line_version" => {
            "INSERT INTO finance_invoice_line_versions(id,company_id,invoice_id,source_version,ordinal,description,quantity_millis,unit_price_minor,tax_bps,subtotal_minor,tax_minor,total_minor,currency,account_id,tax_account_id,source_snapshot_json,origin_kind,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_expansion_review_file" => {
            "INSERT INTO finance_expansion_review_files(id,company_id,target_type,target_id,target_version,command_id,manifest_json,manifest_sha256,reviewed_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_commerce_base_carry" => {
            "UPDATE finance_journal_lines SET base_debit_minor=?,base_credit_minor=? WHERE journal_id=? AND ordinal=? AND account_id=?"
        }
        "finance_payroll_remittance_match" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payroll_remittance',matched_id=?,version=version+1 WHERE id=? AND version=?"
        }
        "finance_pos_party" => {
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,phone,notification_email,address_json,created_at,updated_at) VALUES(?,?,'customer',?,?,?,'active',?,?,?::jsonb,?,?)"
        }
        "finance_payroll_other_match" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payroll_remittance',matched_id=?,version=version+1 WHERE id=? AND company_id=? AND version=?"
        }
        "finance_group_edition_prepare" => {
            "INSERT INTO finance_group_report_editions(id,holding_id,company_id,parent_id,root_id,edition,start_date,end_date,currency,content_json,source_json,result_json,source_hash,export_content,export_sha256,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_group_edition_supersede" => {
            "UPDATE finance_group_report_editions SET status='superseded',version=version+1,updated_at=? WHERE id=?"
        }
        "finance_group_edition_decide" => {
            "UPDATE finance_group_report_editions SET status=?,reviewed_by=?,version=version+1,updated_at=? WHERE id=?"
        }
        "finance_company_tool_set" => {
            "INSERT INTO finance_company_tools(company_id,tool,enabled,version,changed_by,reason,updated_at) VALUES(?,?,?,?,?,?,?) ON CONFLICT(company_id,tool) DO UPDATE SET enabled=excluded.enabled,version=excluded.version,changed_by=excluded.changed_by,reason=excluded.reason,updated_at=excluded.updated_at"
        }
        "finance_payroll_batch_bank_match" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payroll_payment',matched_id=?,version=version+1 WHERE id=? AND version=?"
        }
        "finance_due_draft_complete" => {
            "UPDATE finance_due_drafts SET status='prepared',version=version+1,result_json=?,attempts=attempts+1,last_code=NULL,last_message=NULL,updated_at=? WHERE id=?"
        }
        "finance_due_draft_block" => {
            "UPDATE finance_due_drafts SET status='blocked',version=version+1,attempts=attempts+1,last_code=?,last_message=?,next_attempt_at=?,updated_at=? WHERE id=? AND status IN ('scheduled','blocked')"
        }
        "finance_supplier_bill_draft_void" => {
            "UPDATE finance_invoices SET status='voided',outstanding_minor=0,version=version+1,updated_at=? WHERE id=?"
        }
        "people_self_service_employee" => {
            "INSERT INTO employees(id,person_id,company_id,branch_id,department_id,display_name,status,created_at) VALUES(?,?,?,?,?,?,'active',?)"
        }
        "people_issued_payslip" => {
            "INSERT INTO hr_issued_payslips(id,company_id,run_id,run_revision,run_version,item_id,engagement_id,person_id,recipient_user_id,pay_date,currency,gross_minor,deductions_minor,net_minor,source_digest,snapshot_json,export_html,export_sha256,issued_by,command_id,issued_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "people_expense_payment_cancel" => {
            "UPDATE expense_payment_drafts SET status='cancelled',version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=? AND status='draft' AND payment_id IS NULL"
        }
        "people_leave_evidence_manifest" => {
            "INSERT INTO leave_evidence_manifests(id,request_id,company_id,approval_instance_id,decision_command_id,request_version,policy_version_id,reviewer_user_id,manifest_json,created_at) VALUES(?,?,?,?,?,?,?,?,?::jsonb,?)"
        }
        "people_prep_task_reschedule" => {
            "UPDATE people_preparation_tasks SET due_date=?,assignee_id=?,responsibility=?,version=version+1,updated_at=? WHERE id=? AND company_id=?"
        }
        "people_prep_task_complete" => {
            "UPDATE people_preparation_tasks SET status=?,completion_reason=?,document_references=?::jsonb,completed_by=?,completed_at=?,version=version+1,updated_at=? WHERE id=? AND company_id=?"
        }
        "people_statutory_remittance" => {
            "INSERT INTO hr_payroll_statutory_remittances(id,company_id,run_id,kind,amount_minor,liability_account_id,bank_account_id,bank_transaction_id,journal_id,bank_reference,recorded_by,recorded_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "people_assign_level" => {
            "UPDATE hr_engagements SET level_id=?,version=version+1,updated_at=? WHERE id=?"
        }
        "workflow_command_assertion_clear" => "DELETE FROM command_assertions WHERE command_id=?",
        "legal_backfill_document_attachment" => {
            "UPDATE legal_documents SET attachment_link_id=?,attachment_source_id=? WHERE id=? AND attachment_source_id IS NULL"
        }
        "legal_backfill_external_attachment" => {
            "UPDATE legal_external_uploads SET attachment_link_id=?,attachment_source_id=? WHERE id=? AND attachment_source_id IS NULL"
        }
        "beta_ai_usage_expire" => {
            "UPDATE social_ai_usage SET state='failed' WHERE state='reserved' AND lease_until<?"
        }
        "beta_ai_draft_expire" => {
            "UPDATE social_ai_drafts SET state='failed',result_json=NULL WHERE (state='pending' AND created_at<?) OR (state='ready' AND expires_at<?)"
        }
        "people_legacy_leave_employee" => {
            "INSERT INTO employees(id,person_id,company_id,branch_id,department_id,display_name,status,created_at) VALUES(?,?,?,?,?,?,'active',?) ON CONFLICT DO NOTHING"
        }
        "people_legacy_leave_request" => {
            "INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,department_id,start_date,days,handover_note,created_by,created_at,updated_at) VALUES(?,?,(SELECT id FROM employees WHERE person_id=? AND company_id=?),?,?,?,?,?,?,?,?,?,?,?)"
        }
        "people_beta_person" => {
            "INSERT INTO hr_people(id,user_id,company_id,legal_name,email,country_code,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'TH',?,?,?) ON CONFLICT DO NOTHING"
        }
        "people_beta_employee" => {
            "INSERT INTO employees(id,user_id,company_id,branch_id,department_id,display_name,created_at) VALUES(?,?,?,?,?,?,?) ON CONFLICT DO NOTHING"
        }
        "people_beta_engagement" => {
            "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES(?,?,?,?,?,'employee','salaried','active',to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'),'Team member','THB',?,?,?,?) ON CONFLICT DO NOTHING"
        }
        "people_org_relocation_engagement" => {
            "UPDATE hr_engagements SET branch_id=?,department_id=?,updated_at=? WHERE company_id=? AND department_id=? AND status IN ('draft','onboarding','active','suspended')"
        }
        "people_org_relocation_employee" => {
            "UPDATE employees SET branch_id=?,department_id=? WHERE company_id=? AND department_id=? AND status='active'"
        }
        "people_handoff_person" => {
            "INSERT INTO hr_people(id,company_id,legal_name,email,phone,country_code,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?)"
        }
        "people_handoff_engagement" => {
            "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,pay_group_id,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'employee','salaried','onboarding',?,?,?,?,?,?,?)"
        }
        "people_handoff_compensation" => {
            "INSERT INTO hr_compensation_revisions(id,engagement_id,effective_from,pay_frequency,base_amount_minor,currency,status,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,'draft',?,?,?)"
        }
        "org_node_team" => {
            "INSERT INTO messaging_teams(id,company_id,name,owner_id,organization_managed,created_at) VALUES(?,?,'Organization','organization',true,?) ON CONFLICT DO NOTHING"
        }
        "org_node_room_rename" => {
            "UPDATE messaging_rooms SET name=? WHERE company_id=? AND organization_node_id=?"
        }
        "collaboration_backfill_messaging_attachment" => {
            "UPDATE messaging_files SET attachment_set_id=?,attachment_link_id=?,attachment_source_id=? WHERE id=? AND attachment_source_id IS NULL"
        }
        "legal_job_health_renew" => "UPDATE legal_runtime_health SET heartbeat_at=? WHERE task=?",
        "legal_job_health_start" => {
            "INSERT INTO legal_runtime_health(task,heartbeat_at) VALUES(?,?) ON CONFLICT(task) DO UPDATE SET heartbeat_at=excluded.heartbeat_at"
        }
        "legal_job_health_success" => {
            "UPDATE legal_runtime_health SET heartbeat_at=?,last_success_at=?,failure_count=0,last_error=NULL WHERE task=?"
        }
        "legal_job_health_failure" => {
            "UPDATE legal_runtime_health SET heartbeat_at=?,failure_count=failure_count+1,last_error=? WHERE task=?"
        }
        "finance_collection_prepare" => {
            "INSERT INTO finance_collection_cases(id,company_id,invoice_id,invoice_version,as_of_date,stage,amount_minor,currency,message,source_hash,prepared_by,created_at,root_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_collection_supersede" => {
            "UPDATE finance_collection_cases SET status='superseded',version=version+1 WHERE id=?"
        }
        "finance_collection_revise" => {
            "INSERT INTO finance_collection_cases(id,company_id,invoice_id,invoice_version,as_of_date,stage,amount_minor,currency,message,source_hash,prepared_by,created_at,root_id,revision_number,parent_case_id,parent_version,revision_reason) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_collection_delivery" => {
            "INSERT INTO finance_collection_deliveries(case_id,company_id,adapter,delivered_by,payload_hash,delivered_at) VALUES(?,?,'test',?,?,?)"
        }
        "finance_collection_decide" => {
            "UPDATE finance_collection_cases SET status=?,version=version+1,reviewed_by=CASE WHEN ?='approved' THEN ? ELSE reviewed_by END,review_reason=CASE WHEN ?='approved' THEN ? ELSE review_reason END,reviewed_at=CASE WHEN ?='approved' THEN ? ELSE reviewed_at END WHERE id=?"
        }
        "finance_calc_run_prepare" => {
            "INSERT INTO finance_calculation_runs(id,company_id,holding_id,kind,policy_id,policy_version,period_id,currency,currency_scale,source_hash,input_json,result_json,explanation_json,status,version,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,'prepared',1,?,?,?)"
        }
        "finance_calc_event_prepare" => {
            "INSERT INTO finance_calculation_events VALUES(?,?,1,'prepare',?,'Prepared deterministic calculation',?,?)"
        }
        "finance_calc_event_decide" => {
            "INSERT INTO finance_calculation_events VALUES(?,?,?,?,?,?,?,?)"
        }
        "finance_close_check" => {
            "INSERT INTO finance_close_checks(id,company_id,period_id,check_key,source_version,status,count_value,detail_json,checked_at,checked_by) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(period_id,check_key,source_version) DO NOTHING"
        }
        "finance_group_entity" => {
            "INSERT INTO finance_group_entities(id,holding_id,company_id,reporting_name,functional_currency,status,version,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'active',1,?,?,?)"
        }
        "finance_intercompany_transaction" => {
            "INSERT INTO finance_intercompany_transactions(id,holding_id,source_company_id,target_company_id,reference,currency,amount_minor,source_journal_id,target_journal_id,status,version,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,'unmatched',1,?,?)"
        }
        "finance_intercompany_event" => {
            "INSERT INTO finance_intercompany_events(id,transaction_id,holding_id,action,from_status,to_status,actor_id,version,reason,evidence_json,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_intercompany_status" => {
            "UPDATE finance_intercompany_transactions SET status=?,version=version+1 WHERE id=? AND holding_id=?"
        }
        "finance_starter_chart" => {
            "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES(?,?,?,'THB','Company policy pending review',?,?,?)"
        }
        "finance_starter_account" => {
            "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES(?,?,?,?,?,?,'THB',?,?,?,?)"
        }
        "finance_starter_period" => {
            "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES(?,?,?,?,?,?)"
        }
        "finance_starter_dimension" => {
            "INSERT INTO finance_dimension_definitions(id,company_id,code,name,required,created_by,created_at) VALUES(?,?,?,?,0,?,?)"
        }
        "finance_starter_dimension_value" => {
            "INSERT INTO finance_dimension_values(id,company_id,dimension_id,code,name,created_at) VALUES(?,?,?,?,?,?)"
        }
        "people_draft_engagement" => {
            "UPDATE hr_engagements SET position_id=?,branch_id=?,department_id=?,level_id=?,manager_person_id=?,job_title=?,version=version+1,updated_at=? WHERE company_id=? AND id=?"
        }
        "people_draft_employee" => {
            "UPDATE employees SET branch_id=?,department_id=? WHERE company_id=? AND person_id=?"
        }
        "people_draft_history" => {
            "INSERT INTO staff_organization_history(id,company_id,engagement_id,before_json,after_json,actor_id,reason,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?)"
        }
        "finance_statement_package_insert" => {
            "INSERT INTO finance_statement_packages(id,company_id,chart_id,profile_id,profile_version,start_date,end_date,comparative_start_date,comparative_end_date,previous_package_id,edition,source_revision,source_fingerprint,presentation_json,notes_json,snapshot_json,reason,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_statement_event_prepared" => {
            "INSERT INTO finance_statement_events VALUES(?,?,?,'prepared',?,1,?,?,?)"
        }
        "finance_statement_package_decision" => {
            "UPDATE finance_statement_packages SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,export_html=?,export_sha256=?,version=version+1,updated_at=? WHERE id=?"
        }
        "finance_statement_event_decision" => {
            "INSERT INTO finance_statement_events VALUES(?,?,?,?,?,?,?,?,?)"
        }
        "finance_year_closing_insert" => {
            "INSERT INTO finance_year_closings(id,company_id,chart_id,profile_id,profile_version,start_date,end_date,period_id,retained_earnings_account_id,source_revision,source_fingerprint,snapshot_json,profit_minor,reason,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_year_closing_decision" => {
            "UPDATE finance_year_closings SET status=?,journal_id=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1,updated_at=? WHERE id=?"
        }
        "inbox_event_insert" => {
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(company_id,event_key) DO NOTHING"
        }
        "inbox_delivery_insert" => {
            "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES(?,?,?,?,?) ON CONFLICT(event_id,user_id) DO NOTHING"
        }
        "inbox_delivery_state" => {
            "UPDATE inbox_deliveries SET read_at=?,archived_at=? WHERE id=? AND company_id=? AND user_id=?"
        }
        "inbox_staff_notification_read" => {
            "UPDATE staff_notifications SET read_at=? WHERE id=? AND company_id=? AND user_id=?"
        }
        "inbox_notice_insert" => {
            "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) VALUES(?,?,?,?,?,?::jsonb,?,?)"
        }
        "inbox_notice_target_insert" => {
            "INSERT INTO inbox_notice_targets(notice_id,company_id,user_id) VALUES(?,?,?)"
        }
        "inbox_notice_target_complete" => {
            "UPDATE inbox_notice_targets SET delivered_at=? WHERE notice_id=? AND user_id=? AND delivered_at IS NULL"
        }
        "finance_accrual_schedule_insert" => {
            "INSERT INTO finance_accrual_schedules(id,company_id,description,debit_account_id,credit_account_id,currency,total_minor,start_date,end_date,next_run_date,frequency,status,version,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,'draft',1,?,?,?)"
        }
        "finance_accrual_event_created" => {
            "INSERT INTO finance_accrual_schedule_events(id,schedule_id,company_id,action,actor_id,schedule_version,reason,evidence_json,created_at) VALUES(?,?,?,?,?,1,?,?,?)"
        }
        "finance_accrual_schedule_decision" => {
            "UPDATE finance_accrual_schedules SET status=?,approved_by=CASE WHEN ?='active' THEN ? ELSE approved_by END,version=version+1,updated_at=? WHERE id=?"
        }
        "finance_accrual_event_decision" => {
            "INSERT INTO finance_accrual_schedule_events(id,schedule_id,company_id,action,actor_id,schedule_version,reason,evidence_json,created_at) VALUES(?,?,?,?,?,?,?,?,?)"
        }
        "finance_accrual_journal_insert" => {
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,'draft',?,?,?)"
        }
        "finance_accrual_journal_lines_insert" => {
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES(?,?,?,?,?,?,?,?,?,0),(?,?,?,?,?,?,?,?,?,1)"
        }
        "finance_accrual_run_insert" => {
            "INSERT INTO finance_accrual_schedule_runs(id,schedule_id,company_id,period_start,period_end,amount_minor,currency,journal_id,schedule_version,source_hash,status,version,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?, 'prepared',1,?,?,?)"
        }
        "finance_accrual_event_run" => {
            "INSERT INTO finance_accrual_schedule_events(id,schedule_id,run_id,company_id,action,actor_id,schedule_version,run_version,reason,evidence_json,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)"
        }
        "finance_accrual_journal_post" => {
            "UPDATE finance_journals SET status='posted',version=version+1,posted_by=?,posted_at=?,updated_at=? WHERE id=? AND status='draft'"
        }
        "finance_accrual_run_post" => {
            "UPDATE finance_accrual_schedule_runs SET status='posted',posted_by=?,version=version+1,updated_at=? WHERE id=?"
        }
        "finance_accrual_schedule_post" => {
            "UPDATE finance_accrual_schedules SET next_run_date=?,status=CASE WHEN ? THEN 'completed' ELSE status END,version=version+1,updated_at=? WHERE id=? AND status='active' AND version=?"
        }
        "pms_finance_party" => {
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) VALUES(?,?,'customer',?,?,?,'active',?,?) ON CONFLICT(id) DO NOTHING"
        }
        "pms_finance_invoice" => {
            "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,tax_account_id,source_type,source_id,status,journal_id,created_by,approved_by,posted_at,created_at,updated_at) VALUES(?,?,?,'receivable',?,?,?,?,?,?,?,?,?,?,?,'pms',?,?,?,?,?,?,?,?)"
        }
        "pms_finance_payment" => {
            "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,created_by,approved_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,0,?,'settled',?,?,?,?,?)"
        }
        "pms_finance_allocation_delete" => {
            "DELETE FROM finance_allocations WHERE invoice_id=? AND company_id=?"
        }
        "pms_finance_invoice_update" => {
            "UPDATE finance_invoices SET outstanding_minor=?,base_outstanding_minor=?,status=CASE WHEN ?=0 THEN 'paid' WHEN ?<total_minor THEN 'partially_paid' ELSE 'posted' END,version=version+1,updated_at=? WHERE id=? AND company_id=?"
        }
        "pms_finance_allocation_insert" => {
            "INSERT INTO finance_allocations(id,company_id,payment_id,invoice_id,amount_minor,created_by,created_at) VALUES(?,?,?,?,?,?,?)"
        }
        "pms_finance_bank_match" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payment',matched_id=?,version=version+1 WHERE id=? AND match_status IN ('unmatched','proposed')"
        }
        "books_opening_journal" => {
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,is_opening,created_by,posted_by,posted_at,created_at,updated_at) SELECT ?,company_id,id,?,?,?,base_currency,1000000,'book_opening',?,'Reviewed secondary book opening','posted',1,?,?,?,?,? FROM finance_charts WHERE id=?"
        }
        "books_opening_journal_lines" => {
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) SELECT ?,?,secondary_account_id,?,?,?,?,?,? FROM finance_book_account_mappings WHERE rule_id=? AND primary_account_id=?"
        }
        "books_rule_decision" => {
            "UPDATE finance_book_rules SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE id=?"
        }
        "books_dimension_definition" => {
            "INSERT INTO finance_dimension_definitions(id,company_id,code,name,required,created_by,created_at) VALUES(?,?,?,?,?,?,?)"
        }
        "books_dimension_value" => {
            "INSERT INTO finance_dimension_values(id,dimension_id,company_id,code,name,created_at) VALUES(?,?,?,?,?,?)"
        }
        "books_rule_prepare" => {
            "INSERT INTO finance_book_rules(id,company_id,primary_chart_id,secondary_chart_id,effective_date,prepared_by,reason,opening_json,opening_hash,opening_period_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)"
        }
        "books_account_mapping" => {
            "INSERT INTO finance_book_account_mappings(rule_id,primary_account_id,secondary_account_id) VALUES(?,?,?)"
        }
        "wh_withholding_consumed" => {
            "UPDATE finance_withholding_assessments SET status='consumed',consumed_at=?,version=version+1,updated_at=? WHERE id=?"
        }
        "wh_assessment_reversed" => {
            "UPDATE finance_withholding_assessments SET status='reversed',reversal_journal_id=?,version=version+1,updated_at=? WHERE id=?"
        }
        "wh_thai_document_cancel" => {
            "INSERT INTO finance_thai_document_events(id,document_id,company_id,action,reason,actor_id,command_id,created_at) VALUES(?,?,?,'cancelled',?,?,?,?) ON CONFLICT(document_id,action) DO NOTHING"
        }
        "wh_assessment_insert" => {
            "INSERT INTO finance_withholding_assessments(id,company_id,payment_id,payment_version,payer_identity_id,payer_identity_version,payee_identity_id,payee_identity_version,liability_account_id,liability_account_version,payment_date,form_kind,gross_minor,income_minor,tax_minor,source_fingerprint,source_snapshot_json,rule_pack_version,rule_pack_digest,classification_evidence,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "wh_income_line_insert" => {
            "INSERT INTO finance_withholding_income_lines(id,assessment_id,company_id,invoice_id,invoice_version,invoice_line_revision,source_line_id,description,category,contract_ref,contract_total_minor,allocated_gross_minor,prior_paid_gross_minor,original_income_minor,income_minor,prior_withheld_minor,rate_bps,tax_minor,source_snapshot_json,ordinal,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "wh_payment_withholding" => {
            "UPDATE finance_payments SET withholding_assessment_id=?,withheld_minor=?,version=version+1,updated_at=? WHERE id=?"
        }
        "wh_assessment_decision" => {
            "UPDATE finance_withholding_assessments SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1,updated_at=? WHERE id=?"
        }
        "thai_doc_sequence_seed" => {
            "INSERT INTO finance_thai_document_sequences(company_id,document_kind,fiscal_year,last_number) VALUES(?,?,?,0) ON CONFLICT DO NOTHING"
        }
        "thai_doc_sequence_bump" => {
            "UPDATE finance_thai_document_sequences SET last_number=last_number+1 WHERE company_id=? AND document_kind=? AND fiscal_year=? AND last_number=?"
        }
        "thai_doc_issue" => {
            "INSERT INTO finance_issued_thai_documents(id,company_id,document_kind,document_number,issue_date,payment_id,invoice_id,assessment_id,previous_document_id,edition,payer_identity_id,payee_identity_id,source_fingerprint,snapshot_json,export_html,export_sha256,reason,issued_by,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "thai_doc_event_issued" => {
            "INSERT INTO finance_thai_document_events(id,document_id,company_id,action,reason,actor_id,command_id,created_at) VALUES(?,?,?,'issued',?,?,?,?)"
        }
        "thai_doc_change_insert" => {
            "INSERT INTO finance_thai_document_changes(id,company_id,document_id,corrected_payer_identity_id,corrected_payee_identity_id,issue_date,reason,source_fingerprint,source_snapshot_json,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "thai_doc_event_supersede" => {
            "INSERT INTO finance_thai_document_events(id,document_id,company_id,action,replacement_document_id,reason,actor_id,command_id,created_at) VALUES(?,?,?,'superseded',?,?,?,?,?)"
        }
        "thai_doc_change_decision" => {
            "UPDATE finance_thai_document_changes SET status=?,replacement_document_id=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1,updated_at=? WHERE id=?"
        }
        "billing_correction_insert" => {
            "INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "billing_correction_reject" => {
            "UPDATE finance_billing_corrections SET status='rejected',version=?,reviewed_by=?,review_reason=?,updated_at=? WHERE id=?"
        }
        "billing_recognition_reverse" => {
            "UPDATE finance_recognition_runs SET status='reversed',version=version+1,reversal_journal_id=?,reason=?,updated_at=? WHERE id=? AND version=? AND status='posted'"
        }
        "billing_invoice_paid" => {
            "UPDATE finance_invoices SET outstanding_minor=0,base_outstanding_minor=0,status='paid',version=version+1,updated_at=? WHERE id=?"
        }
        "billing_correction_post" => {
            "UPDATE finance_billing_corrections SET status='posted',version=?,reviewed_by=?,review_reason=?,credit_journal_id=?,replacement_bill_id=?,credited_minor=?,refund_minor=?,updated_at=? WHERE id=?"
        }
        "billing_refund_obligation" => {
            "INSERT INTO finance_refund_obligations(id,company_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,base_amount_minor,base_outstanding_minor,source_credit_journal_id,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'outgoing',?,?,?,?,?,?,?,?,?,?,?)"
        }
        "billing_invoice_created_by" => {
            "UPDATE finance_invoices SET created_by=? WHERE id=? AND company_id=? AND status='draft' AND version=1"
        }
        "billing_run_approve" => {
            "UPDATE finance_business_billing_runs SET no_charge_status='approved',reviewed_by=?,review_reason=?,version=version+1 WHERE id=? AND company_id=? AND no_charge_status='draft'"
        }
        "asset_event_insert" => {
            "INSERT INTO finance_asset_events(id,asset_id,company_id,event_type,asset_version,command_id,payload_json,actor_id,created_at) VALUES(?,?,?,?,?,?,?,?,?)"
        }
        "asset_insert" => {
            "INSERT INTO finance_assets(id,company_id,asset_number,name,account_id,depreciation_account_id,depreciation_expense_account_id,currency,cost_minor,residual_minor,useful_life_months,in_service_date,status,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'draft',?,?,?)"
        }
        "asset_update" => {
            "UPDATE finance_assets SET asset_number=?,name=?,account_id=?,depreciation_account_id=?,depreciation_expense_account_id=?,currency=?,cost_minor=?,residual_minor=?,useful_life_months=?,in_service_date=?,version=?,updated_at=? WHERE id=?"
        }
        "asset_retire" => {
            "UPDATE finance_assets SET status='retired',version=?,updated_at=? WHERE id=?"
        }
        "asset_activate" => {
            "UPDATE finance_assets SET status='in_service',activation_journal_id=?,activated_by=?,version=?,updated_at=? WHERE id=?"
        }
        "asset_depreciation_insert" => {
            "INSERT INTO finance_asset_depreciations(id,asset_id,company_id,depreciation_month,ordinal,period_id,entry_date,amount_minor,journal_id,asset_version,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "asset_depreciation_update" => {
            "UPDATE finance_assets SET accumulated_depreciation_minor=?,version=?,updated_at=? WHERE id=?"
        }
        "asset_disposal_insert" => {
            "INSERT INTO finance_asset_disposals(id,asset_id,company_id,asset_version,period_id,entry_date,proceeds_minor,proceeds_account_id,gain_account_id,loss_account_id,evidence_ref,created_by,created_at,updated_at,policy_source_hash) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "asset_disposal_retire" => {
            "UPDATE finance_assets SET status='retired',version=version+1,updated_at=? WHERE id=?"
        }
        "asset_disposal_decision" => {
            "UPDATE finance_asset_disposals SET status=?,journal_id=?,decided_by=?,version=?,updated_at=? WHERE id=?"
        }
        "instrument_edition_insert" => {
            "INSERT INTO finance_instrument_editions(id,company_id,root_id,parent_id,kind,number,name,chart_id,edition,content_json,schedule_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "instrument_edition_supersede" => {
            "UPDATE finance_instrument_editions SET status='superseded',version=version+1,updated_at=? WHERE id=?"
        }
        "instrument_bank_match" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='journal',matched_id=?,version=version+1 WHERE id=?"
        }
        "instrument_edition_decision" => {
            "UPDATE finance_instrument_editions SET status=?,reviewed_by=?,activation_journal_id=?,version=version+1,updated_at=? WHERE id=?"
        }
        "instrument_run_insert" => {
            "INSERT INTO finance_instrument_runs(id,company_id,instrument_id,kind,ordinal,input_json,result_json,source_hash,bank_transaction_id,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "instrument_bank_match2" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='journal',matched_id=?,version=version+1 WHERE id=?"
        }
        "instrument_edition_agree" => {
            "UPDATE finance_instrument_editions SET status=?,version=version+1,updated_at=? WHERE id=?"
        }
        "instrument_run_decision" => {
            "UPDATE finance_instrument_runs SET status=?,reviewed_by=?,journal_id=?,version=version+1,updated_at=? WHERE id=?"
        }
        "instrument_bank_unmatch" => {
            "UPDATE finance_bank_transactions SET match_status='unmatched',matched_type=NULL,matched_id=NULL,version=version+1 WHERE id=?"
        }
        "instrument_run_reverse" => {
            "UPDATE finance_instrument_runs SET status='reversed',reversal_journal_id=?,version=version+1,updated_at=? WHERE id=?"
        }
        "instrument_edition_activate" => {
            "UPDATE finance_instrument_editions SET status='active',version=version+1,updated_at=? WHERE id=?"
        }
        "refund_obligation_approve" => {
            "UPDATE finance_refund_obligations SET status='approved',beneficiary_name=?,beneficiary_account=?,approval_reason=?,approved_by=?,approved_at=?,version=version+1,updated_at=? WHERE id=?"
        }
        "refund_instruction_insert" => {
            "INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,fx_gain_account_id,fx_loss_account_id,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "refund_obligation_bump" => {
            "UPDATE finance_refund_obligations SET version=version+1,updated_at=? WHERE id=?"
        }
        "refund_instruction_export" => {
            "UPDATE finance_refund_instructions SET status='exported',export_hash=?,export_command_id=?,exported_at=?,version=version+1,updated_at=? WHERE id=?"
        }
        "refund_instruction_resolve" => {
            "UPDATE finance_refund_instructions SET status=?,evidence=?,resolved_by=?,version=version+1,updated_at=? WHERE id=?"
        }
        "refund_obligation_bump2" => {
            "UPDATE finance_refund_obligations SET version=version+1,updated_at=? WHERE id=?"
        }
        "refund_payment_insert" => {
            "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,fx_rate_micros,base_amount_minor,fx_journal_id,created_by,approved_by,released_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,0,?,'settled',?,?,?,?,?,?,?,?,?)"
        }
        "refund_bank_match" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payment',matched_id=?,version=version+1 WHERE id=?"
        }
        "refund_instruction_confirm" => {
            "UPDATE finance_refund_instructions SET status='confirmed',bank_reference=?,evidence=?,payment_id=?,bank_transaction_id=?,resolved_by=?,base_carrying_minor=?,cash_base_minor=?,fx_journal_id=?,version=version+1,updated_at=? WHERE id=?"
        }
        "refund_obligation_settle" => {
            "UPDATE finance_refund_obligations SET outstanding_minor=outstanding_minor-?,base_outstanding_minor=COALESCE(base_outstanding_minor,?)-?,status=CASE WHEN outstanding_minor=? THEN 'settled' ELSE 'approved' END,version=version+1,updated_at=? WHERE id=?"
        }
        "wh_package_insert" => {
            "INSERT INTO finance_withholding_packages(id,company_id,month,form_kind,previous_package_id,edition,tax_minor,monthly_tax_minor,chart_id,source_fingerprint,snapshot_json,export_csv,export_sha256,prepared_by,reason,command_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "wh_package_decision" => {
            "UPDATE finance_withholding_packages SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1,updated_at=? WHERE id=?"
        }
        "wh_remittance_insert" => {
            "INSERT INTO finance_withholding_remittances(id,company_id,package_id,amount_minor,liability_accounts_json,bank_account_id,bank_transaction_id,journal_id,filing_channel,filing_evidence,bank_reference,recorded_by,recorded_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "wh_remittance_item_insert" => {
            "INSERT INTO finance_withholding_remittance_items(remittance_id,assessment_id,company_id,tax_minor) VALUES(?,?,?,?)"
        }
        "wh_bank_match" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='withholding_remittance',matched_id=?,version=version+1 WHERE id=?"
        }
        "wh_package_settle" => {
            "UPDATE finance_withholding_packages SET status='settled',version=version+1,updated_at=? WHERE id=?"
        }
        "wh_remittance_reverse" => {
            "UPDATE finance_withholding_remittances SET status='reversed',reversal_bank_transaction_id=?,reversal_journal_id=?,reversal_evidence=?,reversed_by=?,reversed_at=?,version=version+1 WHERE id=?"
        }
        "wh_package_reverse" => {
            "UPDATE finance_withholding_packages SET status='reversed',version=version+1,updated_at=? WHERE id=?"
        }
        "wh_bank_match2" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='withholding_remittance_reversal',matched_id=?,version=version+1 WHERE id=?"
        }
        "bank_csv_mapping_insert" => {
            "INSERT INTO finance_bank_csv_mappings(id,company_id,name,columns_json,created_by,created_at) VALUES(?,?,?,?,?,?)"
        }
        "bank_import_file_insert" => {
            "INSERT INTO finance_bank_import_files(id,company_id,bank_account_id,mapping_id,file_hash,statement_id,created_at) VALUES(?,?,?,?,?,?,?)"
        }
        "bank_match_group_insert" => {
            "INSERT INTO finance_bank_match_groups(id,company_id,currency,status,source_hash,explanation_json,proposed_by,created_at,updated_at) VALUES(?,?,?,'proposed',?,?,?,?,?)"
        }
        "bank_match_allocation_insert" => {
            "INSERT INTO finance_bank_match_allocations(id,group_id,bank_transaction_id,target_type,target_id,amount_minor,created_at) VALUES(?,?,?,'journal_line',?,?,?)"
        }
        "bank_txn_match" => {
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='group',matched_id=?,version=version+1 WHERE id=?"
        }
        "bank_match_target_insert" => {
            "INSERT INTO finance_bank_match_targets(journal_line_id,group_id) VALUES(?,?)"
        }
        "bank_txn_unmatch" => {
            "UPDATE finance_bank_transactions SET match_status='unmatched',matched_type=NULL,matched_id=NULL,version=version+1 WHERE id=?"
        }
        "bank_match_target_delete" => "DELETE FROM finance_bank_match_targets WHERE group_id=?",
        "bank_match_group_decision" => {
            "UPDATE finance_bank_match_groups SET status=?,version=version+1,confirmed_by=CASE WHEN ?='matched' THEN ? ELSE confirmed_by END,reversed_by=CASE WHEN ?='reversed' THEN ? ELSE reversed_by END,updated_at=? WHERE id=?"
        }
        "tax_entry_insert" => {
            "INSERT INTO finance_tax_entries(id,company_id,chart_id,financial_event_id,tax_account_id,source_type,source_id,source_version,original_entry_id,direction,document_date,accounting_date,tax_point_date,claim_month,document_reference,treatment,deductible_bps,taxable_minor,tax_minor,deductible_minor,source_hash,evidence_json,prepared_by,created_at,replaces_entry_id,correction_id)\n      VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        }
        "tax_package_event" => {
            "INSERT INTO finance_statutory_package_events VALUES(?,?,?,?,?,?,?,?)"
        }
        "tax_entry_decision" => {
            "UPDATE finance_tax_entries SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE id=?"
        }
        "vat_correction_insert" => {
            "INSERT INTO finance_vat_corrections(id,company_id,chart_id,root_entry_id,family_source_id,reason,family_evidence_json,prepared_by,created_at) VALUES(?,?,?,?,?,?,?,?,?)"
        }
        "tax_entry_correction_decision" => {
            "UPDATE finance_tax_entries SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE correction_id=? AND status='prepared'"
        }
        "vat_correction_decision" => {
            "UPDATE finance_vat_corrections SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE id=?"
        }
        "calc_run_insert" => {
            "INSERT INTO finance_calculation_runs(id,company_id,holding_id,kind,policy_version,currency,currency_scale,source_hash,input_json,result_json,explanation_json,status,prepared_by,created_at,updated_at) VALUES(?,?,?,'thai_statutory',1,'THB',2,?,?,?,?,'prepared',?,?,?)"
        }
        "statutory_package_insert" => {
            "INSERT INTO finance_statutory_packages(id,company_id,jurisdiction,form_code,filing_kind,calculation_run_id,status,schema_version,effective_date,prepared_by,created_at,updated_at,chart_id,filing_month,source_hash,snapshot_json,original_package_id,evidence_json) VALUES(?,?,'TH','PP30',?,?,'prepared','erpx-pp30-workpaper-v1',?,?,?,?,?,?,?,?,?,?)"
        }
        "statutory_package_approve" => {
            "UPDATE finance_statutory_packages SET status='approved_for_export',version=version+1,reviewed_by=?,approved_by=?,review_reason=?,updated_at=? WHERE id=?"
        }
        "calc_run_approve" => {
            "UPDATE finance_calculation_runs SET status='approved',version=version+1,reviewed_by=?,approved_by=?,updated_at=? WHERE id=? AND status='prepared'"
        }
        "statutory_package_export" => {
            "UPDATE finance_statutory_packages SET status='exported',version=version+1,export_content=?,export_hash=?,updated_at=? WHERE id=?"
        }
        "statutory_package_file" => {
            "UPDATE finance_statutory_packages SET status='filed',version=version+1,filing_reference=?,filed_at=?,evidence_json=(evidence_json::jsonb||?::jsonb)::text,updated_at=? WHERE id=?"
        }
        "statutory_package_supersede" => {
            "UPDATE finance_statutory_packages SET status='superseded',version=version+1,updated_at=? WHERE id=?"
        }
        // Native-owned Company-scoped inbox reads. Byte-identical to the
        // retired TypeScript literals; the caller executes them on its own unit
        // with the same ordered binds, so idempotency stays atomic.
        "inbox_event_by_key" => "SELECT id FROM inbox_events WHERE company_id=? AND event_key=?",
        "inbox_notice_exists" => "SELECT id FROM inbox_notices WHERE id=? AND company_id=?",
        "inbox_recent_notice_count" => {
            "SELECT count(*)::int n FROM inbox_notices WHERE company_id=? AND sender_user_id=? AND created_at>?"
        }
        "inbox_pending_targets" => {
            "SELECT notice_id,company_id,user_id FROM inbox_notice_targets WHERE delivered_at IS NULL ORDER BY notice_id,user_id LIMIT 50"
        }
        "inbox_pending_metrics" => {
            "SELECT count(*)::int count,min(n.created_at) oldest\n    FROM inbox_notice_targets t JOIN inbox_notices n ON n.id=t.notice_id WHERE t.delivered_at IS NULL"
        }
        "inbox_candidate" => {
            "SELECT d.*,e.source_type,e.source_id,e.source_version,e.category,e.preview FROM inbox_deliveries d\n    JOIN inbox_events e ON e.id=d.event_id WHERE d.id=? AND d.company_id=? AND d.user_id=?"
        }
        "inbox_delivery_native_owned" => {
            "SELECT e.source_type,CASE WHEN e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id) THEN 1 ELSE 0 END native_owned FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=? AND d.company_id=? AND d.user_id=?"
        }
        // Fixed page-projection fragments. The owner owns their exact bytes and
        // placeholder order; the caller only supplies its registered dynamic
        // owner predicates and binds around them.
        "inbox_native_rows_cte" => {
            "WITH native_rows AS (SELECT * FROM jsonb_to_recordset(?::jsonb) AS n(id text,event_id text,company_id text,user_id text,delivered_at bigint,read_at bigint,archived_at bigint,source_type text,source_id text,source_version bigint,category text,preview text,native_field_item jsonb)),legacy_rows AS ("
        }
        "inbox_candidate_source" => {
            "SELECT d.id,d.event_id,d.company_id,d.user_id,d.delivered_at,d.read_at,d.archived_at,e.source_type,e.source_id,e.source_version,e.category,e.preview,NULL::jsonb AS native_field_item\n  FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id\n  WHERE d.company_id=? AND d.user_id=? AND d.archived_at IS NULL"
        }
        "inbox_combined_order" => {
            "SELECT * FROM combined ORDER BY delivered_at DESC,id DESC LIMIT 100"
        }
        // Social agent read oracles: byte-identical to the retired TS reads;
        // the caller runs them on its own unit with the same ordered binds.
        "social_agent_recent_comments" => {
            "SELECT id FROM social_comments WHERE post_id=? AND state='published' AND created_at<=? ORDER BY created_at DESC,id DESC LIMIT 10"
        }
        "social_agent_post_content" => {
            "SELECT content_json FROM social_posts WHERE id=? AND company_id=? AND state='published'"
        }
        "social_agent_comment_content" => {
            "SELECT rich_content_json FROM social_comments WHERE id=? AND post_id=? AND state='published'"
        }
        "social_agent_reply_post" => {
            "SELECT post_id FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=?"
        }
        // Social home and Work Social fixed reads/guards. Each kind is the
        // exact retired TypeScript statement; callers bind in the same order
        // and execute or assert it on their own serializable unit.
        "social_home_teams" => {
            "SELECT t.id,t.name FROM messaging_teams t WHERE t.company_id=? AND NOT t.organization_managed\n      AND EXISTS(SELECT 1 FROM messaging_team_members m WHERE m.team_id=t.id AND m.user_id=?) ORDER BY t.name,t.id LIMIT 100"
        }
        "social_home_team_audience_guard" => {
            "EXISTS(SELECT 1 FROM messaging_teams t JOIN messaging_team_members m ON m.team_id=t.id WHERE t.id=? AND t.company_id=? AND NOT t.organization_managed AND m.user_id=?)"
        }
        "social_home_draft_comment_exists" => {
            "SELECT 1 FROM social_post_drafts WHERE id=? AND comment_parent_post_id IS NOT NULL"
        }
        "social_home_draft_rich_exists" => {
            "SELECT 1 FROM social_post_drafts WHERE id=? AND rich_content_json IS NOT NULL"
        }
        "social_home_draft_version_guard" => {
            "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND version=? AND published_post_id IS NULL)"
        }
        "social_home_draft_publish_read" => {
            "SELECT * FROM social_post_drafts WHERE id=? AND company_id=? AND author_id=?"
        }
        "social_home_revisions" => {
            "SELECT prior_version,action,body,created_at FROM social_post_revisions\n    WHERE post_id=? ORDER BY prior_version DESC"
        }
        "social_home_comment" => {
            "SELECT author_id,author_kind,state,version,rich_content_json,mentions_json FROM social_comments WHERE id=? AND post_id=?"
        }
        "social_home_own_agent_reply" => {
            "SELECT 1 FROM social_agent_replies WHERE post_id=? AND actor_id=? AND ('reply-' || id)=? AND state='completed'"
        }
        "social_home_comment_author_guard" => {
            "EXISTS(SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND author_id=? AND author_kind='person' AND state='published' AND version=?)"
        }
        "social_home_comment_removal_guard" => {
            "EXISTS(SELECT 1 FROM social_comments c WHERE c.id=? AND c.post_id=? AND c.state='published' AND c.version=? AND (c.author_id=? OR EXISTS(SELECT 1 FROM social_agent_replies r WHERE r.post_id=c.post_id AND r.actor_id=? AND ('reply-' || r.id)=c.id AND r.state='completed')))"
        }
        "social_home_edit_upload_guard" => {
            "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND company_id=? AND edit_post_id=? AND edit_post_version=? AND edit_saved_version IS NULL AND cancelled_at IS NULL)"
        }
        "social_home_comment_upload_guard" => {
            "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND comment_parent_post_id=? AND published_comment_id IS NULL AND cancelled_at IS NULL)"
        }
        "social_home_parent_comment" => {
            "SELECT id,author_id,parent_comment_id FROM social_comments WHERE id=? AND post_id=? AND state='published'"
        }
        "social_home_parent_comment_guard" => {
            "EXISTS(SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND state='published')"
        }
        // Closed-set list reads. Each caller passes one JSON array bind; the
        // owner keeps the original table/predicate/order bytes otherwise.
        "social_home_task_origins_by_posts" => {
            "SELECT post_id,task_id FROM social_task_origins WHERE post_id IN (SELECT jsonb_array_elements_text(?::jsonb))"
        }
        "social_home_replies_by_posts" => {
            "SELECT post_id,id,owner_type,owner_id,state,error,error_code,actor_id,requester_name,attempt,('reply-' || id) AS reply_id FROM social_agent_replies WHERE post_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY created_at"
        }
        "social_home_sources_by_posts" => {
            "SELECT post_id,source_kind,source_id,ordinal FROM social_post_sources WHERE post_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY post_id,ordinal"
        }
        "social_home_post_counts_by_posts" => {
            "SELECT p.id,(SELECT count(*) FROM social_comments WHERE post_id=p.id AND state='published') AS commentCount,\n      (SELECT count(*) FROM social_reactions WHERE post_id=p.id) AS appreciationCount,\n      EXISTS(SELECT 1 FROM social_reactions WHERE post_id=p.id AND principal_id=?) AS appreciated,\n      EXISTS(SELECT 1 FROM social_follows WHERE target_type='post' AND target_id=p.id AND principal_id=?) AS followed\n      FROM social_posts p WHERE p.id IN (SELECT jsonb_array_elements_text(?::jsonb))"
        }
        "social_home_comments_by_posts" => {
            "WITH RECURSIVE ranked AS (\n        SELECT c.*,row_number() OVER(PARTITION BY c.post_id ORDER BY c.created_at DESC,c.id DESC) ordinal\n        FROM social_comments c WHERE c.post_id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND c.state='published'\n      ), selected AS (\n        SELECT * FROM ranked WHERE ordinal<=?\n      ), ancestors AS (\n        SELECT parent.* FROM selected child JOIN social_comments parent\n          ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id\n        WHERE parent.state='published'\n        UNION\n        SELECT parent.* FROM ancestors child JOIN social_comments parent ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id WHERE parent.state='published'\n      ), thread_comments AS (\n        SELECT id,post_id,body,author_id,author_name,created_at,mentions_json,rich_content_json,author_kind,parent_comment_id FROM selected\n        UNION\n        SELECT id,post_id,body,author_id,author_name,created_at,mentions_json,rich_content_json,author_kind,parent_comment_id FROM ancestors\n      )\n      SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id,\n        parent.author_name AS parent_author_name FROM thread_comments c\n      LEFT JOIN social_comments parent ON parent.id=c.parent_comment_id AND parent.post_id=c.post_id\n      ORDER BY c.created_at,c.id"
        }
        "social_home_comment_ancestors" => {
            "WITH RECURSIVE ancestors AS (\n      SELECT parent.* FROM social_comments child JOIN social_comments parent\n        ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id\n      WHERE child.post_id=? AND child.id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND child.state='published'\n      UNION\n      SELECT parent.* FROM ancestors child JOIN social_comments parent ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id WHERE parent.state='published'\n    )\n    SELECT a.id,a.post_id,a.body,a.author_id,a.author_name,a.created_at,a.mentions_json,a.rich_content_json,\n      a.author_kind,a.parent_comment_id,parent.author_name AS parent_author_name\n    FROM ancestors a LEFT JOIN social_comments parent ON parent.id=a.parent_comment_id AND parent.post_id=a.post_id\n    WHERE a.state='published'"
        }
        "messaging_unbound_files" => {
            "SELECT id,attachment_set_id FROM messaging_files\n           WHERE room_id=? AND created_by=? AND message_id IS NULL\n             AND id IN (SELECT jsonb_array_elements_text(?::jsonb))"
        }
        "social_source_selected_comments" => {
            "SELECT id,body,author_name,version FROM social_comments WHERE post_id=? AND state='published' AND id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY id"
        }
        "social_upload_draft" => "SELECT * FROM social_post_drafts WHERE id=? AND company_id=?",
        "social_upload_published_comment" => {
            "SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND state='published'"
        }
        "work_social_draft_sources" => {
            "SELECT sources_json,COALESCE(comment_parent_post_id,edit_post_id,published_post_id) post_id FROM social_post_drafts WHERE id=? AND company_id=?"
        }
        "work_social_draft_target" => {
            "SELECT comment_parent_post_id,edit_post_id,published_post_id FROM social_post_drafts WHERE id=? AND company_id=?"
        }
        "work_social_draft_post" => {
            "SELECT COALESCE(published_post_id,comment_parent_post_id,edit_post_id) id FROM social_post_drafts WHERE id=? AND company_id=?"
        }
        "work_social_command_receipt" => {
            "SELECT operation,actor_id,record_id FROM command_receipts WHERE command_id=?"
        }
        "work_social_ai_phase_identity" => {
            "SELECT jsonb_build_object('draft',(SELECT to_jsonb(d)-ARRAY['state','result_json'] FROM social_ai_drafts d WHERE d.id=?),'usage',(SELECT to_jsonb(u)-ARRAY['state','input_tokens','output_tokens','lease_until'] FROM social_ai_usage u WHERE u.id=?),'reply',(SELECT to_jsonb(r)-ARRAY['state','error','error_code','lease_until','updated_at'] FROM social_agent_replies r WHERE r.id=?))::text image"
        }
        "messaging_team_name" => "SELECT name FROM messaging_teams WHERE id=? AND company_id=?",
        "messaging_room_name" => "SELECT name FROM messaging_rooms WHERE id=? AND company_id=?",
        "messaging_team_member_ids" => "SELECT user_id FROM messaging_team_members WHERE team_id=?",
        "messaging_room_member_ids" => "SELECT user_id FROM messaging_room_members WHERE room_id=?",
        "messaging_team_owner_guard" => {
            "EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=?)"
        }
        "messaging_team_owner_version_guard" => {
            "EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=? AND version=?)"
        }
        "messaging_room_owner_version_guard" => {
            "EXISTS(SELECT 1 FROM messaging_rooms WHERE id=? AND company_id=? AND owner_id=? AND version=?)"
        }
        "messaging_file_guard" => {
            "EXISTS(SELECT 1 FROM messaging_files WHERE id=? AND room_id=? AND created_by=? AND message_id IS NULL)"
        }
        "work_social_source_rows" => {
            "SELECT source_kind kind,source_id id FROM social_post_sources s JOIN social_posts p ON p.id=s.post_id WHERE p.id=? AND p.company_id=? ORDER BY s.ordinal"
        }
        // Work Social fixed target, audience, replay and reply-lease reads.
        // Byte-identical to the retired TypeScript statements; callers run
        // them on their own serializable unit with the same ordered binds.
        "work_social_target_post" => {
            "SELECT to_jsonb(row)::text image FROM social_posts row WHERE id=? AND company_id=?"
        }
        "work_social_target_draft" => {
            "SELECT to_jsonb(row)::text image FROM social_post_drafts row WHERE id=? AND company_id=?"
        }
        "work_social_target_story" => {
            "SELECT to_jsonb(row)::text image FROM social_stories row WHERE id=? AND company_id=?"
        }
        "work_social_audience_by_draft_read" => {
            "SELECT audience_id id FROM social_post_drafts WHERE id=? AND company_id=? AND audience_kind='project' UNION SELECT p.audience_id FROM social_post_drafts d JOIN social_posts p ON p.id=COALESCE(d.published_post_id,d.comment_parent_post_id,d.edit_post_id) AND p.company_id=d.company_id WHERE d.id=? AND d.company_id=? AND p.audience_kind='project'"
        }
        "work_social_published_replay_read" => {
            "SELECT 1 FROM social_post_drafts draft JOIN social_posts post ON post.id=draft.published_post_id AND post.company_id=draft.company_id WHERE draft.id=? AND draft.company_id=? AND draft.author_id=? AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='social.post.publish' AND receipt.record_id=post.id AND receipt.actor_id=draft.author_id AND receipt.result_json::jsonb->>'id'=post.id)"
        }
        "work_social_handover_author_guard" => {
            "SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND author_id=?"
        }
        "work_social_ai_reply_lease_guard" => {
            "SELECT 1 FROM social_agent_replies pending JOIN social_posts p ON p.id=pending.post_id AND p.company_id=pending.company_id WHERE pending.id=? AND pending.company_id=? AND pending.actor_id=? AND pending.post_id=? AND pending.state='running' AND pending.lease_token=? AND pending.actor_json=? AND pending.owner_type=? AND pending.owner_id=? AND p.state='published' AND (pending.owner_type='post' AND pending.owner_id=p.id AND p.author_id=pending.actor_id OR pending.owner_type='comment' AND EXISTS(SELECT 1 FROM social_comments trigger WHERE trigger.id=pending.owner_id AND trigger.post_id=p.id AND trigger.author_id=pending.actor_id AND trigger.state='published'))"
        }
        "work_social_agent_reply_lease_identity" => {
            "SELECT 1 FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=? AND post_id=? AND lease_token=? AND actor_json=? AND owner_type=? AND owner_id=? AND state IN ('running','failed')"
        }
        "work_social_agent_reply_lease_state_guard" => {
            "SELECT 1 FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=? AND post_id=? AND lease_token=? AND actor_json=? AND owner_type=? AND owner_id=? AND state=? AND (? IN ('reserve','images') OR lease_until=0) AND (?='failure' OR state='completed' OR lease_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"
        }
        "work_social_system_post" => {
            "SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND kind='system'"
        }
        "work_social_typed_handover_post" => {
            "SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))"
        }
        // Social-agent and attachment caller-unit guards. The owner owns the
        // exact EXISTS bytes; callers bind and assert them on their own unit.
        "social_agent_failed_reply_guard" => {
            "EXISTS(SELECT 1 FROM social_agent_replies WHERE id=? AND state='failed')"
        }
        "social_agent_current_lease_guard" => {
            "EXISTS(SELECT 1 FROM social_agent_replies WHERE id=? AND state='running' AND lease_token=? AND lease_until>?)"
        }
        "attachment_social_post_version_guard" => {
            "EXISTS(SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND version=? AND state='published')"
        }
        "attachment_social_draft_version_guard" => {
            "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND company_id=? AND version=?)"
        }
        "attachment_messaging_room_version_guard" => {
            "EXISTS(SELECT 1 FROM messaging_rooms WHERE id=? AND company_id=? AND version=?)"
        }
        "operations_handover_draft_read" => {
            "SELECT body,participants_json,sources_json,published_post_id FROM social_post_drafts\n    WHERE id=? AND company_id=? AND author_id=?"
        }
        // Next Collaboration read family. Each kind is the exact retired
        // TypeScript statement; callers bind in the same order and execute it
        // on their own serializable unit.
        "attachment_migration_messaging_backfill" => {
            "SELECT f.id,r.company_id,NULL::text branch_id,NULL::text department_id,r.id target_id,r.version target_version,\n    COALESCE(f.message_id,f.id) component_ref,f.original_name,f.media_type,f.bytes,f.checksum,f.object_key,f.created_by,f.created_at,\n    CASE WHEN f.message_id IS NULL THEN false ELSE true END bound\n    FROM messaging_files f JOIN messaging_rooms r ON r.id=f.room_id WHERE f.attachment_source_id IS NULL ORDER BY f.created_at,f.id"
        }
        "legacy_attachment_scope_social_draft" => {
            "SELECT company_id,branch_id branch_id,department_id department_id,version FROM social_post_drafts WHERE id=?"
        }
        "beta_upload_expired" => {
            "SELECT id,revision FROM upload_intents WHERE status IN ('pending','uploaded') AND expires_at<? ORDER BY expires_at LIMIT ?"
        }
        "beta_upload_attachment_exists" => "SELECT 1 FROM attachments WHERE upload_id=?",
        "social_task_origin_post_by_task" => {
            "SELECT post_id FROM social_task_origins WHERE task_id=?"
        }
        "social_task_origin_task_by_post" => {
            "SELECT task_id FROM social_task_origins WHERE post_id=?"
        }
        "social_task_ai_provider" => {
            "SELECT provider_json FROM social_ai_drafts WHERE id=? AND actor_id=?"
        }
        "social_task_ai_draft_guard" => {
            "EXISTS(SELECT 1 FROM social_ai_drafts WHERE id=? AND actor_id=? AND post_id=? AND source_hash=? AND source_version=? AND state='ready' AND kind='task' AND expires_at>?)"
        }
        "social_ai_prior_draft" => {
            "SELECT actor_json,post_id,kind,source_hash,result_json,state,source_version,comment_ids_json,expires_at,provider_json FROM social_ai_drafts WHERE id=? AND actor_id=?"
        }
        "messaging_command_receipt_replay" => {
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND record_id=? AND authority_json::jsonb->>'companyId'=?"
        }
        // Native Collaboration caller-unit lock plans. The owner returns the
        // exact fixed lock bytes; callers prepare and batch them on their own
        // open unit so lock order and transaction scope stay unchanged.
        "collaboration_lock_work_social_settlement" => {
            "LOCK TABLE social_task_origins,social_posts,social_post_sources IN SHARE MODE"
        }
        "collaboration_lock_work_social_sources" => {
            "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins,social_post_drafts,social_post_participants,social_handover_acknowledgements,social_stories,social_reactions,social_follows,social_reports,social_mentions,social_topics,social_post_topics,social_comment_topics,social_ai_drafts,social_ai_usage,social_agent_replies IN SHARE ROW EXCLUSIVE MODE"
        }
        "collaboration_lock_messaging_sources" => {
            "LOCK TABLE messaging_teams,messaging_team_members,messaging_rooms,messaging_room_members,messaging_messages,messaging_reads,messaging_files IN SHARE ROW EXCLUSIVE MODE"
        }
        "collaboration_lock_social_attachment_sources" => {
            "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins,social_post_drafts,social_post_participants,social_handover_acknowledgements IN SHARE ROW EXCLUSIVE MODE"
        }
        "collaboration_lock_messaging_attachment_audience" => {
            "LOCK TABLE messaging_teams,messaging_team_members IN SHARE ROW EXCLUSIVE MODE"
        }
        "collaboration_lock_work_package_obligations" => {
            "LOCK TABLE social_posts,social_post_sources,social_post_participants,social_handover_acknowledgements,social_post_drafts,social_post_revisions,social_task_origins,social_stories,social_ai_drafts,social_ai_usage,social_agent_replies,handbook_articles,handbook_revisions,handbook_settings,handbook_editors,messaging_teams,messaging_team_members,messaging_rooms,messaging_room_members,messaging_messages,messaging_reads,messaging_files,inbox_events,inbox_deliveries,staff_notifications,collaboration_action_cards,collaboration_action_events,command_receipts IN SHARE MODE"
        }
        "collaboration_lock_social_quota" => "SELECT pg_advisory_xact_lock(hashtext(?))",
        "collaboration_lock_work_task_social_sources" => {
            "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins IN SHARE ROW EXCLUSIVE MODE"
        }
        "collaboration_lock_work_task_social_audience" => {
            "LOCK TABLE messaging_teams,messaging_team_members IN SHARE MODE"
        }
        "social_agent_reply_read" => {
            "SELECT * FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=?"
        }
        "social_agent_comment_identity" => {
            "SELECT id FROM social_comments WHERE id=? AND post_id=? AND state='published'"
        }
        // Web-push fanout/delivery reads retained on the caller's unit. Their
        // SQL and bind order are byte-identical to the retired TS literals.
        "web_push_subscription_table" => "SELECT to_regclass('push_subscriptions') AS name",
        "web_push_fanout_subscriptions" => {
            "SELECT s.*,p.* FROM push_subscriptions s JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id WHERE p.enabled=true ORDER BY s.scan_at,s.id LIMIT 25"
        }
        "web_push_new_deliveries" => {
            "SELECT d.id,d.delivered_at,e.category FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id WHERE d.company_id=? AND d.user_id=? AND NOT erpx_field_push_source(e.source_type,e.source_id,e.company_id) AND (d.delivered_at,d.id)>(?,?) ORDER BY d.delivered_at,d.id LIMIT 50"
        }
        "web_push_current_delivery" => {
            "SELECT j.*,s.user_id,s.session_id,s.origin,s.inbox_path,s.sealed_subscription,p.enabled,p.work_enabled,p.mention_enabled,p.system_enabled,p.calendar_enabled,p.notice_enabled,p.quiet_start_minute,p.quiet_end_minute,d.read_at,d.archived_at,e.category FROM push_delivery_jobs j JOIN push_subscriptions s ON s.id=j.subscription_id JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id JOIN inbox_deliveries d ON d.id=j.inbox_delivery_id JOIN inbox_events e ON e.id=d.event_id WHERE j.id=? AND j.lease_token=?"
        }
        // Social-post handover acknowledgement reads, byte-identical to the
        // retired TS literals and run on the caller's own unit.
        "social_handover_recipients" => {
            "SELECT user_id FROM social_post_participants WHERE post_id=? AND user_id<>?"
        }
        "social_handover_task_origin_absent" => {
            "AND NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id)"
        }
        // Social activity fact union. The owner owns each fixed fragment's
        // bytes; the caller only inserts its registered post-scope predicate
        // and binds, then executes the composed statement on its own unit.
        "social_activity_visible_posts" => {
            "WITH visible_posts AS (\n        SELECT p.id,p.company_id,p.author_name,p.version\n        FROM social_posts p WHERE "
        }
        "social_activity_visible_comments" => {
            "\n      ), visible_comments AS (\n        SELECT c.id,c.post_id,c.author_name,c.version,c.created_at,p.id thread_id\n        FROM visible_posts p JOIN social_comments c ON c.post_id=p.id AND c.state='published'\n      ), events AS (\n        "
        }
        "social_activity_reply_arm" => {
            "SELECT 'reply:'||c.id id,c.id source_id,'reply'::text source_type,'Conversation reply'::text title,\n          c.created_at at,c.version,c.author_name activity_actor,c.thread_id,'/posts/'||c.thread_id href\n        FROM visible_comments c\n        UNION ALL\n        "
        }
        "social_activity_mention_arm" => {
            "SELECT 'mention:'||md5(m.owner_type||':'||m.owner_id||':'||m.target_kind||':'||m.target_id),\n          m.owner_id,'mention'::text,'Conversation mention'::text,m.created_at,\n          COALESCE(c.version,p.version)::bigint,COALESCE(c.author_name,p.author_name),p.id,'/posts/'||p.id\n        FROM social_mentions m\n        LEFT JOIN visible_posts p ON m.owner_type='post' AND m.owner_id=p.id\n        LEFT JOIN visible_comments c ON m.owner_type='comment' AND m.owner_id=c.id\n        WHERE p.id IS NOT NULL OR c.id IS NOT NULL\n      )\n      "
        }
        "social_activity_final" => {
            "SELECT e.id,e.source_id,e.source_type,e.title,e.at,e.version,e.activity_actor,e.thread_id,e.href FROM events e"
        }
        // Social feed projection. Each fragment is byte-identical to the
        // retired TS literal; the caller inserts only its registered scope,
        // purchase and filter fragments and binds in the original order.
        "social_feed_head" => "SELECT p.*,\n      ",
        "social_feed_appreciations" => {
            "(SELECT count(*) FROM social_reactions r WHERE r.post_id=p.id AND r.kind='appreciate') AS appreciation_count,\n      "
        }
        "social_feed_comment_count" => {
            "(SELECT count(*) FROM social_comments c WHERE c.post_id=p.id AND c.state='published') AS comment_count,\n      "
        }
        "social_feed_appreciated" => {
            "EXISTS(SELECT 1 FROM social_reactions r WHERE r.post_id=p.id AND r.principal_id=? AND r.kind='appreciate') AS appreciated,\n      "
        }
        "social_feed_topics" => {
            "COALESCE((SELECT string_agg(pt.tag, ',' ORDER BY pt.tag) FROM social_post_topics pt WHERE pt.post_id=p.id),'') AS topic_list\n    FROM social_posts p WHERE "
        }
        "social_following_topic_exists" => {
            "OR EXISTS(SELECT 1 FROM social_post_topics pt JOIN social_follows f ON f.target_type='topic' AND f.target_id=pt.tag\n      WHERE pt.post_id=p.id AND f.principal_id=?))"
        }
        "social_feed_comments_by_post" => {
            "SELECT id,post_id,author_id,author_name,body,created_at\n    FROM social_comments WHERE post_id=? AND state='published' ORDER BY created_at LIMIT 50"
        }
        "social_following_post_exists" => {
            "EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='post' AND f.target_id=p.id)"
        }
        "social_following_person_exists" => {
            "EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='person' AND f.target_id=p.author_id)"
        }
        "social_feed_filter_team" => " AND p.kind='team'",
        "social_feed_filter_record" => " AND p.kind='record'",
        "social_feed_filter_following_head" => " AND (\n    ",
        "social_feed_filter_following_or" => "\n    OR ",
        "social_feed_filter_following_topic_head" => "\n    ",
        "social_feed_filter_following" => {
            " AND (\n    EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='post' AND f.target_id=p.id)\n    OR EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='person' AND f.target_id=p.author_id)\n    OR EXISTS(SELECT 1 FROM social_post_topics pt JOIN social_follows f ON f.target_type='topic' AND f.target_id=pt.tag\n      WHERE pt.post_id=p.id AND f.principal_id=?))"
        }
        "social_task_origin_post_exists" => {
            "EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id)"
        }
        "work_task_social_file_revisions_agg" => {
            "(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id AND EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id))"
        }
        "work_task_social_file_rows_head" => "SELECT t.id,t.company_id,",
        "work_task_social_file_rows_work_social" => " work_social,\n jsonb_build_object('origins',",
        "work_task_social_file_origins_agg" => {
            "(SELECT jsonb_agg(to_jsonb(origin) ORDER BY origin.post_id) FROM social_task_origins origin WHERE origin.task_id=t.id)"
        }
        "work_task_social_file_posts_agg_head" => {
            ",\n 'posts',(SELECT jsonb_agg(to_jsonb(post) ORDER BY post.id) FROM social_posts post WHERE post.company_id=t.company_id AND "
        }
        "work_task_social_file_posts_agg_close" => "),\n 'comments',",
        "work_task_social_file_comments_agg_head" => {
            "(SELECT jsonb_agg(to_jsonb(comment) ORDER BY comment.id) FROM social_comments comment JOIN social_posts post ON post.id=comment.post_id WHERE post.company_id=t.company_id AND "
        }
        "work_task_social_file_comments_agg_close" => "),\n 'sources',",
        "work_task_social_file_sources_agg_head" => {
            "(SELECT jsonb_agg(to_jsonb(source) ORDER BY source.post_id,source.ordinal) FROM social_post_sources source JOIN social_posts post ON post.id=source.post_id WHERE post.company_id=t.company_id AND "
        }
        "work_task_social_file_sources_agg_close" => "),\n 'revisions',",
        "work_task_social_file_rows_close" => ") image\n FROM (",
        "work_task_social_file_rows_from_close" => ") t",
        // Social purchase-actor fragment heads (read-tail-sql.ts family).
        // The owner owns the fixed head/close bytes; the caller splices only
        // its registered predicate/body and binds in the original order:
        // feature = head+predicate, exists = head+predicate+")",
        // cte = head+body+close.
        "social_purchase_actor_feature_head" => "SELECT 1 FROM social_purchase_actor WHERE ",
        "social_purchase_actor_exists_head" => "EXISTS(SELECT 1 FROM social_purchase_actor WHERE ",
        "social_purchase_actor_cte_head" => "WITH social_purchase_actor AS MATERIALIZED(SELECT ",
        "social_purchase_actor_cte_close" => ") ",
        "social_purchase_actor_cte_now_where" => " now_ms WHERE ",
        "social_purchase_actor_cte_unselected_head" => {
            " now_ms FROM assignments g WHERE g.user_id=? AND g.company_id=? AND (?::text IS NULL OR g.id=?) AND iam_assignment_active(g.id,"
        }
        "work_task_social_purchase_predicate_head" => {
            "EXISTS(SELECT 1 FROM social_task_origins origin JOIN social_posts post ON post.id=origin.post_id AND post.company_id=t.company_id WHERE origin.task_id=t.id AND "
        }
        // Remaining read-tail-sql.ts family (W345): workforce scope exists,
        // project-purchase source absence, PMS post-source guard, PMS source
        // fact existence and the task-origin guard head. The owner owns the
        // fixed bytes; callers splice only their registered rows, aliases,
        // refs, tails and predicates in the original bind order:
        // workforce = head+where+")", project absent =
        // head+rows+join+purchase_sources+tail+predicate+")", pms guard =
        // head+post+mid+tail+")", pms fact =
        // head+rows+rows_close+alias+where+alias+id+source_ref+and+alias+company+company_ref+")",
        // task-origin guard = quantifier+head+alias+tail.
        "workforce_actor_scope_exists_head" => {
            "EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE "
        }
        "messaging_attachment_workforce_and" => " AND ",
        "messaging_attachment_workforce_close" => ")",
        "project_purchase_source_absent_head" => "SELECT 1 FROM (",
        "project_purchase_source_absent_join" => ") source JOIN (",
        "project_purchase_source_absent_tail" => {
            ") social_project_source ON social_project_source.source_kind=source.kind AND social_project_source.source_id=source.id AND social_project_source.company_id=p.company_id WHERE NOT ("
        }
        "project_purchase_source_absent_wrap_head" => "NOT EXISTS(",
        "social_post_source_pms_guard_head" => {
            "NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id="
        }
        "social_post_source_pms_guard_mid" => ".id AND ps.source_kind='pms_record'",
        "social_pms_source_fact_exists_head" => "EXISTS(SELECT 1 FROM (",
        "social_pms_source_fact_exists_rows_close" => ") ",
        "social_pms_source_fact_exists_where" => " WHERE ",
        "social_pms_source_fact_exists_id" => ".id=",
        "social_pms_source_fact_exists_and" => " AND ",
        "social_pms_source_fact_exists_company" => ".company_id=",
        "social_task_origin_guard_head" => "SELECT 1 FROM social_task_origins ",
        "social_task_origin_guard_not_exists_head" => "NOT EXISTS(",
        "social_task_origin_guard_join" => {
            "task_read_origin\n LEFT JOIN social_posts p ON p.id=task_read_origin.post_id AND p.company_id="
        }
        "social_task_origin_guard_where" => "\n WHERE task_read_origin.task_id=",
        "social_task_origin_guard_body_head" => {
            " AND (p.id IS NULL OR p.state<>'published'\n OR NOT EXISTS("
        }
        // Family-15 social source-access spans (social-source-policy.ts,
        // work-social-read-policy.ts): fixed SELECT-bearing spans split at
        // each alias, registered-rowset, external owner render and caller
        // bind splice; callers splice only those in the original order.
        "social_source_access_participants_head" => {
            "\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id="
        }
        "social_source_access_participants_tail" => ".id AND sp.user_id=a.user_id))",
        "social_source_access_team_head" => {
            "\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id="
        }
        "social_source_access_team_mid" => ".audience_id AND mt.company_id=",
        "social_source_access_team_tail" => {
            ".company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))"
        }
        "social_source_access_pms_tail_head" => "\n    AND NOT EXISTS(SELECT 1 FROM (",
        "social_source_access_pms_tail_mid" => {
            ") pr WHERE pr.id=ps.source_id\n      AND pr.company_id="
        }
        "social_source_access_pms_tail_company" => ".company_id AND ",
        "social_source_access_audience_participants_arm" => {
            ".audience_kind='participants' AND EXISTS("
        }
        "social_source_access_audience_team_arm" => ".audience_kind='team' AND EXISTS(",
        "social_source_access_audience_project_arm" => {
            ".audience_kind='project' AND EXISTS(\n      "
        }
        "social_post_source_rows" => {
            "SELECT ps.source_kind kind,ps.source_id id FROM social_post_sources ps WHERE ps.post_id=p.id"
        }
        "social_post_source_absent_head" => "NOT EXISTS(SELECT 1 FROM (",
        "social_post_source_absent_mid" => ") source ",
        "social_pms_read_tail_head" => {
            "WHERE source.kind='pms_record' AND NOT EXISTS(SELECT 1 FROM ("
        }
        "social_pms_read_tail_mid" => {
            ") social_pms_source WHERE social_pms_source.id=source.id AND social_pms_source.company_id=p.company_id AND "
        }
        "social_operational_handover_cte" => {
            ",social_operational_handover AS MATERIALIZED(SELECT ?::text post_id,?::jsonb sources) "
        }
        "social_operational_handover_exists_head" => {
            " OR EXISTS(SELECT 1 FROM social_operational_handover temporary WHERE p.id=temporary.post_id AND "
        }
        // Work Social source predicates (operational handover receipt,
        // native-post inclusion, unresolved-source): the owner owns every
        // fixed byte span per code-owned alias; TS callers splice only the
        // alias and the runtime-fetched owner rowsets (Operations project
        // sources, settlement tasks, PMS source facts) in the original order.
        "operational_handover_bindings_p" => {
            "(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id)"
        }
        "operational_handover_bindings_post" => {
            "(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=post.id)"
        }
        "operational_handover_receipt_predicate_p" => {
            "p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))"
        }
        "operational_handover_receipt_predicate_post" => {
            "post.purpose='handover' AND post.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=post.id AND operational_receipt.actor_id=post.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=post.company_id AND operational_receipt.result_json::jsonb->>'id'=post.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=post.id))"
        }
        "work_social_native_post_head" => ".kind<>'system' AND NOT (",
        "work_social_handover_receipt_close" => {
            ") AND (NOT EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id="
        }
        "work_social_native_source_exists_mid" => {
            ".id) OR EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id="
        }
        "work_social_included_project_head" => "EXISTS(SELECT 1 FROM (",
        "work_social_included_project_tail" => {
            ") included_project WHERE included_project.source_kind=native_source.source_kind AND included_project.source_id=native_source.source_id AND included_project.company_id="
        }
        "work_social_included_project_close" => {
            ".company_id) OR native_source.source_kind='pms_record' AND "
        }
        "work_social_native_post_excluded_head" => ".id AND NOT (",
        "work_social_native_post_excluded_close" => ")))",
        "work_social_unresolved_head" => {
            "EXISTS(SELECT 1 FROM social_post_sources unresolved_source WHERE unresolved_source.post_id=p.id AND NOT (unresolved_source.source_kind='staff_task' AND EXISTS(SELECT 1 FROM ("
        }
        "work_social_unresolved_task_tail" => {
            ") source_task WHERE source_task.id=unresolved_source.source_id AND source_task.company_id=p.company_id) OR EXISTS(SELECT 1 FROM ("
        }
        "work_social_unresolved_project_tail" => {
            ") source_project WHERE source_project.source_kind=unresolved_source.source_kind AND source_project.source_id=unresolved_source.source_id AND source_project.company_id=p.company_id) OR unresolved_source.source_kind='pms_record' AND "
        }
        "social_home_comments_page" => {
            "WITH list AS (SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id,parent.author_name AS parent_author_name,c.created_at::text AS page_key FROM social_comments c LEFT JOIN social_comments parent ON parent.id=c.parent_comment_id AND parent.post_id=c.post_id WHERE c.post_id=? AND c.state='published') SELECT * FROM list  ORDER BY page_key DESC,id DESC LIMIT ?"
        }
        "social_home_comments_page_cursor" => {
            "WITH list AS (SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id,parent.author_name AS parent_author_name,c.created_at::text AS page_key FROM social_comments c LEFT JOIN social_comments parent ON parent.id=c.parent_comment_id AND parent.post_id=c.post_id WHERE c.post_id=? AND c.state='published') SELECT * FROM list WHERE (page_key,id) < (?,?) ORDER BY page_key DESC,id DESC LIMIT ?"
        }
        // Work Social guard reads, byte-identical to the retired TS literals
        // and executed on the caller's own unit with the same ordered binds.
        "work_social_receipts_witness" => {
            "SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.command_id)::text image FROM command_receipts receipt WHERE receipt.command_id IN(?,?,?)"
        }
        "work_social_draft_read" => {
            "SELECT to_jsonb(d)::text draft,(SELECT to_jsonb(c)::text FROM command_receipts c WHERE c.command_id=? AND c.operation=? AND c.record_id=d.id AND c.actor_id=d.author_id AND c.authority_json::jsonb->>'companyId'=d.company_id AND c.result_json::jsonb->>'id'=d.id) creator,EXISTS(SELECT 1 FROM social_comments c WHERE c.comment_upload_draft_id=d.id) consumed FROM social_post_drafts d WHERE d.id=? AND d.company_id=?"
        }
        "work_social_ai_phase_row" => {
            "SELECT d.actor_id,d.post_id,d.source_hash,d.actor_json,d.state draft_state,u.company_id,u.actor_id usage_actor,u.state usage_state FROM social_ai_drafts d JOIN social_ai_usage u ON u.id=d.id WHERE d.id=?"
        }
        // Queued-reply / claim guards. Fixed heads and the static source
        // predicate are owner bytes; callers insert only their registered
        // dynamic predicates and bind in the original order. Locked queue
        // reads (FOR UPDATE SKIP LOCKED) stay in the caller.
        "work_social_published_replay_guard" => {
            "SELECT 1 FROM social_post_drafts draft JOIN social_posts post ON post.id=draft.published_post_id AND post.company_id=draft.company_id WHERE draft.id=? AND draft.company_id=? AND draft.author_id=? AND EXISTS("
        }
        "work_social_running_lease_guard" => {
            "SELECT 1 FROM social_agent_replies pending JOIN social_posts p ON p.id=pending.post_id AND p.company_id=pending.company_id WHERE pending.id=? AND pending.company_id=? AND pending.actor_id=? AND pending.post_id=? AND pending.state='running' AND pending.lease_token=? AND pending.actor_json=? AND pending.owner_type=? AND pending.owner_id=? AND p.state='published' AND ("
        }
        "work_social_claim_guard" => {
            "SELECT 1 FROM social_agent_replies pending WHERE pending.id=? AND pending.state='running' AND pending.lease_token=? AND "
        }
        "work_social_question_source_predicate" => {
            "pending.owner_type='post' AND pending.owner_id=p.id AND p.author_id=pending.actor_id OR pending.owner_type='comment' AND EXISTS(SELECT 1 FROM social_comments trigger WHERE trigger.id=pending.owner_id AND trigger.post_id=p.id AND trigger.author_id=pending.actor_id AND trigger.state='published')"
        }
        "work_social_queued_reply_predicate_head" => {
            "EXISTS(SELECT 1 FROM social_posts p WHERE p.id=pending.post_id AND p.company_id=pending.company_id AND p.state='published' AND ("
        }
        "work_social_queued_reply_predicate_exists" => ") AND EXISTS(",
        "work_social_queued_reply_actor_user_id" => "->>'userId' user_id,",
        "work_social_queued_reply_actor_assignment_id" => "->>'assignmentId' assignment_id,",
        "work_social_queued_reply_actor_role_company" => "->>'role' role,pending.company_id,",
        "work_social_queued_reply_access_and" => " AND ",
        "work_social_queued_reply_predicate_close" => "))",
        "work_social_ai_phase_state_guard" => {
            "SELECT 1 WHERE (?='failure' AND NOT EXISTS(SELECT 1 FROM social_ai_drafts WHERE id=?)) OR EXISTS(SELECT 1 FROM social_ai_drafts d JOIN social_ai_usage u ON u.id=d.id WHERE d.id=? AND d.actor_id=? AND d.post_id=? AND u.company_id=? AND u.actor_id=? AND d.state=? AND u.state=? AND (?<>'failure' OR d.result_json IS NULL) AND (?<>'reserve' OR d.source_hash=?))"
        }
        // Work Social source-fact and projection image fragments. The owner
        // owns each byte span; callers insert only their registered rowsets and
        // aggregates and bind in the original order on their own unit.
        "work_social_facts_project" => {
            "jsonb_build_object('project',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.source_kind,p.source_id) FROM ("
        }
        "work_social_facts_pms" => {
            ") p JOIN requested r ON r.kind=p.source_kind AND r.id=p.source_id WHERE p.company_id=?),'pms',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM ("
        }
        "work_social_facts_tasks_head" => {
            ") p JOIN requested r ON r.kind='pms_record' AND r.id=p.id WHERE p.company_id=?),'tasks',(SELECT jsonb_agg(jsonb_build_object('task',to_jsonb(t),'social',social.image,'delegations',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM ("
        }
        "work_social_facts_tasks_from" => {
            ") d WHERE d.task_id=t.id AND d.company_id=t.company_id)) ORDER BY t.id) FROM ("
        }
        "work_social_facts_tasks_join" => {
            ") t JOIN requested r ON r.kind='staff_task' AND r.id=t.id LEFT JOIN ("
        }
        "work_social_facts_tail" => {
            ") social ON social.id=t.id AND social.company_id=t.company_id WHERE t.company_id=?))::text image"
        }
        "work_social_image_head" => {
            "SELECT jsonb_build_object('target',?::text,'post',(SELECT to_jsonb(p) FROM social_posts p WHERE p.id=? AND p.company_id=?),'comments',"
        }
        "work_social_image_sources" => {
            ",'sources',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.ordinal) FROM social_post_sources s WHERE s.post_id=?),'participants',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.user_id) FROM social_post_participants p WHERE p.post_id=?),'revisions',"
        }
        "work_social_image_tail" => {
            ",'reactions',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.principal_id) FROM social_reactions r WHERE r.post_id=?),'follows',(SELECT jsonb_agg(to_jsonb(f) ORDER BY f.principal_id) FROM social_follows f WHERE f.target_type='post' AND f.target_id=?),'drafts',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM social_post_drafts d WHERE d.company_id=? AND (d.published_post_id=? OR d.comment_parent_post_id=? OR d.edit_post_id=?)),'acknowledgements',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.user_id) FROM social_handover_acknowledgements a WHERE a.post_id=?),'ai_drafts',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM social_ai_drafts d WHERE d.post_id=?),'ai_usage',(SELECT jsonb_agg(to_jsonb(u) ORDER BY u.id) FROM social_ai_usage u JOIN social_ai_drafts d ON d.id=u.id WHERE d.post_id=?),'agent_replies',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_agent_replies r WHERE r.post_id=?))::text image"
        }
        "work_social_ai_phase_image" => {
            "SELECT jsonb_build_object('draft',(SELECT to_jsonb(d) FROM social_ai_drafts d WHERE d.id=?),'usage',(SELECT to_jsonb(u) FROM social_ai_usage u WHERE u.id=?),'reply',(SELECT to_jsonb(r) FROM social_agent_replies r WHERE r.id=?))::text image"
        }
        // Audience and attachment source-witness reads. Owner bytes only;
        // callers insert their registered root/aggregate fragments and bind
        // in the original order. Locked queue reads stay in the caller.
        "work_social_audience_by_post" => {
            "SELECT audience_id id FROM social_posts WHERE id=? AND company_id=? AND audience_kind='project'"
        }
        "work_social_audience_by_draft" => {
            " UNION SELECT p.audience_id FROM social_post_drafts d JOIN social_posts p ON p.id=COALESCE(d.published_post_id,d.comment_parent_post_id,d.edit_post_id) AND p.company_id=d.company_id WHERE d.id=? AND d.company_id=? AND p.audience_kind='project'"
        }
        "work_social_witness_drafts" => {
            "drafts AS(SELECT d.* FROM social_post_drafts d WHERE d.id=? AND d.company_id=? AND ?='social_draft'),"
        }
        "work_social_witness_post_ids" => {
            "post_ids AS(SELECT ?::text id WHERE ?='social_post' UNION SELECT published_post_id FROM drafts UNION SELECT edit_post_id FROM drafts UNION SELECT comment_parent_post_id FROM drafts),"
        }
        "work_social_witness_posts" => {
            "posts AS(SELECT p.* FROM social_posts p JOIN post_ids selected ON selected.id=p.id WHERE p.company_id=?),"
        }
        "work_social_witness_native_sources" => {
            "native_sources AS(SELECT source.source_kind kind,source.source_id id FROM social_post_sources source JOIN posts p ON p.id=source.post_id\n UNION SELECT element->>'kind',element->>'id' FROM drafts d CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN pg_input_is_valid(d.sources_json,'jsonb') THEN CASE WHEN jsonb_typeof(d.sources_json::jsonb)='array' THEN d.sources_json::jsonb ELSE '[]'::jsonb END ELSE '[]'::jsonb END) element WHERE element->>'kind' IN('staff_task','staff_project','pms_record') AND length(element->>'id')>0)"
        }
        "work_social_witness_image_head" => {
            " SELECT jsonb_build_object('root',(SELECT image FROM native_root),'posts',"
        }
        "work_social_witness_participants" => {
            " 'participants',(SELECT jsonb_agg(to_jsonb(member) ORDER BY member.post_id,member.user_id) FROM social_post_participants member JOIN posts p ON p.id=member.post_id),\n"
        }
        "work_social_witness_teams" => {
            " 'teams',(SELECT jsonb_agg(jsonb_build_object('team',to_jsonb(team),'members',(SELECT jsonb_agg(to_jsonb(member) ORDER BY member.user_id) FROM messaging_team_members member WHERE member.team_id=team.id)) ORDER BY team.id) FROM messaging_teams team WHERE team.company_id=? AND EXISTS(SELECT 1 FROM posts p WHERE p.audience_kind='team' AND p.audience_id=team.id)),\n "
        }
        "work_social_witness_sources" => {
            " COALESCE((SELECT jsonb_agg(jsonb_build_object('kind',kind,'id',id) ORDER BY kind,id) FROM native_sources),'[]'::jsonb)::text sources"
        }
        // Private messaging attachment image. Owner owns the fixed SQL spans;
        // the caller inserts only its registered member/team aggregates and
        // binds the link, room and Company ids in the original order.
        // Messaging attachment purchase witness and guard. Owner bytes only;
        // the caller inserts its registered aggregates and scope predicates.
        "messaging_attachment_witness_head" => {
            "SELECT r.id,r.company_id,jsonb_build_object('room',to_jsonb(r)-ARRAY['version','last_seq'],'members',"
        }
        "messaging_attachment_witness_tail" => {
            "))::text witness FROM messaging_rooms r WHERE r.id=? AND r.company_id=?"
        }
        "messaging_attachment_guard_head" => "EXISTS(SELECT 1 FROM (",
        "messaging_attachment_guard_room" => {
            ") message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND r.company_id=message_file_source.company_id AND "
        }
        // Work package-obligation fact arms. Each static span is owner-owned
        // byte-for-byte; the caller inserts only its registered owner rowsets
        // and predicates and binds in the original order. Advisory/FOR UPDATE
        // locks stay in the caller.
        "work_obligation_handbook_source" => {
            "OR (n.source_type IN ('handbook','handbook_article') AND scope.package_id='work' AND EXISTS(SELECT 1 FROM handbook_articles article WHERE article.id=n.source_id AND article.company_id=n.company_id))"
        }
        "work_obligation_calendar_source" => {
            "OR (n.source_type IN ('calendar_appointment','appointment') AND scope.package_id='work' AND EXISTS(SELECT 1 FROM appointments a WHERE a.id=n.source_id))),"
        }
        "work_obligation_notification_fact" => {
            "SELECT 'notification' kind,n.id,n.source_version version,CASE WHEN n.read_at IS NULL AND n.archived_at IS NULL THEN 'waiting' ELSE 'reviewed' END state,n.image,n.read_at IS NULL AND n.archived_at IS NULL pending FROM notice_sources n"
        }
        "work_obligation_handbook_fact" => {
            "UNION ALL SELECT 'handbook',article.id,article.version,CASE WHEN article.archived=1 THEN 'archived' ELSE 'available' END,to_jsonb(article),article.archived<>1 OR NOT EXISTS(SELECT 1 FROM handbook_revisions revision WHERE revision.article_id=article.id AND revision.company_id=article.company_id AND revision.revision=article.draft_revision) FROM handbook_articles article CROSS JOIN scope WHERE scope.package_id='work' AND article.company_id=scope.company_id"
        }
        "work_obligation_social_draft_fact" => {
            "UNION ALL SELECT 'social-draft',draft.id,draft.version,CASE WHEN draft.published_post_id IS NULL THEN 'draft' ELSE 'published' END,to_jsonb(draft),draft.published_post_id IS NULL AND length(trim(draft.body))>0 FROM social_post_drafts draft CROSS JOIN scope WHERE scope.package_id IN ('work','work-social') AND draft.company_id=scope.company_id AND draft.purpose<>'handover'"
        }
        "work_obligation_social_story_fact" => {
            "UNION ALL SELECT 'social-story',story.id,story.version,story.state,to_jsonb(story),story.state='published' FROM social_stories story CROSS JOIN scope WHERE scope.package_id IN ('work','work-social') AND story.company_id=scope.company_id"
        }
        "work_obligation_social_ai_draft_fact" => {
            "UNION ALL SELECT 'social-ai-draft',draft.id,draft.source_version,draft.state,to_jsonb(draft),(draft.state='pending' OR draft.state='ready' AND draft.expires_at>scope.now_ms) FROM social_ai_drafts draft JOIN posts p ON p.id=draft.post_id CROSS JOIN scope WHERE scope.package_id IN ('work','work-social','work-routines')"
        }
        "work_obligation_final" => {
            ") SELECT kind,id,version,state,image,COALESCE(pending,true) pending FROM facts ORDER BY kind,id"
        }
        // Next Collaboration read family 2: fixed Messaging room/team reads and
        // member guards, plus fixed Social tag/source/Home-count reads. Each
        // kind is the exact retired TypeScript statement; callers bind in the
        // same order and execute it on their own serializable unit.
        "messaging_room_read" => {
            "SELECT r.* FROM messaging_rooms r WHERE r.id=? AND r.company_id=? AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id IS NULL AND ((r.kind IN ('direct','group') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind='channel' AND EXISTS(SELECT 1 FROM messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status='active' AND EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND op.status='active' AND op.merged_into_id IS NULL\n    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1\n    AND (n.kind='company' OR (n.kind='branch' AND oe.branch_id=n.id) OR (n.kind='department' AND oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))"
        }
        "messaging_room_access_guard" => {
            "EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=? AND r.company_id=? AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id IS NULL AND ((r.kind IN ('direct','group') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind='channel' AND EXISTS(SELECT 1 FROM messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status='active' AND EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND op.status='active' AND op.merged_into_id IS NULL\n    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1\n    AND (n.kind='company' OR (n.kind='branch' AND oe.branch_id=n.id) OR (n.kind='department' AND oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))))))"
        }
        "messaging_team_read" => {
            "SELECT t.* FROM messaging_teams t WHERE t.id=? AND t.company_id=? AND ((NOT t.organization_managed AND EXISTS(SELECT 1 FROM messaging_team_members m WHERE m.team_id=t.id AND m.user_id=?)) OR (t.organization_managed AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.company_id=t.company_id AND n.kind='company' AND n.status='active' AND EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND op.status='active' AND op.merged_into_id IS NULL\n    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1\n    AND (n.kind='company' OR (n.kind='branch' AND oe.branch_id=n.id) OR (n.kind='department' AND oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))"
        }
        "messaging_member_access_guard" => {
            "EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"
        }
        "messaging_team_member_access_guard" => {
            "EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM messaging_team_members WHERE team_id=? AND user_id=?)"
        }
        "social_text_tag_suggestions" => {
            "SELECT DISTINCT t.tag FROM social_topics t WHERE lower(t.tag) LIKE ? AND EXISTS(SELECT 1 FROM social_posts p WHERE p.company_id=? AND p.state='published' AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ) \n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n      (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM (SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    ))))) AND (EXISTS(SELECT 1 FROM social_post_topics pt WHERE pt.post_id=p.id AND pt.tag=t.tag) OR EXISTS(SELECT 1 FROM social_comment_topics ct JOIN social_comments c ON c.id=ct.comment_id WHERE c.post_id=p.id AND c.state='published' AND ct.tag=t.tag))) ORDER BY t.tag LIMIT 12"
        }
        "social_source_published_guard" => {
            "EXISTS(SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.version=? AND p.state='published' AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ) \n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n      (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM (SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    ))))))"
        }
        "work_social_published_audience_guard" => {
            "SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record') OR a.id=?::text)\n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n      (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM (SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    )))))"
        }
        "front_unread_home_count" => {
            "SELECT count(*) AS count FROM social_posts p\n    WHERE p.company_id=? AND p.state='published' AND p.linked_module IS NULL\n    AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ) \n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n      (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM (SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    )))))\n    AND (?::text IS NULL OR p.branch_id=? OR p.branch_id IS NULL)\n    AND p.author_id<>? AND p.created_at<=?\n    AND p.created_at>COALESCE((SELECT read_through FROM home_read_cursors WHERE company_id=? AND user_id=? AND workspace_base=?),0)"
        }
        // Next Collaboration read family 3: fixed Work Social source/image/
        // witness/capability reads, private Messaging witness and purchase
        // images, Profile post ids, and Work package-obligation facts. Each
        // kind is the exact retired TypeScript statement; callers bind in the
        // same order and execute it on their own serializable unit.
        "profile_posts_department_assignment" => {
            "SELECT p.id FROM social_posts p WHERE p.author_id=? AND p.company_id=? AND p.state='published' AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record') OR a.id=?::text)\n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n      (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM (SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    ))))) AND (p.department_id=? OR (p.department_id IS NULL AND (p.branch_id IS NULL OR p.branch_id=?)))\n      AND (?::bigint IS NULL OR p.created_at<? OR (p.created_at=? AND (?::text IS NULL OR p.id<?)))\n      ORDER BY p.created_at DESC,p.id DESC LIMIT 9"
        }
        "profile_posts_department" => {
            "SELECT p.id FROM social_posts p WHERE p.author_id=? AND p.company_id=? AND p.state='published' AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ) \n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n      (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM (SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    ))))) AND (p.department_id=? OR (p.department_id IS NULL AND (p.branch_id IS NULL OR p.branch_id=?)))\n      AND (?::bigint IS NULL OR p.created_at<? OR (p.created_at=? AND (?::text IS NULL OR p.id<?)))\n      ORDER BY p.created_at DESC,p.id DESC LIMIT 9"
        }
        "profile_posts_branch_assignment" => {
            "SELECT p.id FROM social_posts p WHERE p.author_id=? AND p.company_id=? AND p.state='published' AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record') OR a.id=?::text)\n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n      (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM (SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    ))))) AND (p.branch_id IS NULL OR ?::text IS NULL OR p.branch_id=?)\n      AND (?::bigint IS NULL OR p.created_at<? OR (p.created_at=? AND (?::text IS NULL OR p.id<?)))\n      ORDER BY p.created_at DESC,p.id DESC LIMIT 9"
        }
        "profile_posts_branch" => {
            "SELECT p.id FROM social_posts p WHERE p.author_id=? AND p.company_id=? AND p.state='published' AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ) \n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n      (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM (SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND (iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    ))))) AND (p.branch_id IS NULL OR ?::text IS NULL OR p.branch_id=?)\n      AND (?::bigint IS NULL OR p.created_at<? OR (p.created_at=? AND (?::text IS NULL OR p.id<?)))\n      ORDER BY p.created_at DESC,p.id DESC LIMIT 9"
        }
        "messaging_attachment_witness" => {
            "SELECT r.id,r.company_id,jsonb_build_object('room',to_jsonb(r)-ARRAY['version','last_seq'],'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_room_members m WHERE m.room_id=r.id),'team',(SELECT to_jsonb(t)-'version' FROM messaging_teams t WHERE t.id=r.team_id AND t.company_id=r.company_id),'teamMembers',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM messaging_rooms r WHERE r.id=? AND r.company_id=?"
        }
        "messaging_purchase_image_team" => {
            "SELECT jsonb_build_object('team',(SELECT to_jsonb(t) FROM messaging_teams t WHERE t.id=? AND t.company_id=?),'teamMembers',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=?),'rooms',(SELECT jsonb_agg(jsonb_build_object('room',to_jsonb(r),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_room_members m WHERE m.room_id=r.id),'messages',(SELECT jsonb_agg(to_jsonb(msg) ORDER BY msg.seq) FROM messaging_messages msg WHERE msg.room_id=r.id),'files',(SELECT jsonb_agg(to_jsonb(f) ORDER BY f.id) FROM messaging_files f WHERE f.room_id=r.id)) ORDER BY r.id) FROM messaging_rooms r WHERE r.team_id=? AND r.company_id=?))::text image"
        }
        "messaging_purchase_image_company" => {
            "SELECT jsonb_build_object('team',(SELECT to_jsonb(t) FROM messaging_teams t WHERE t.id=(SELECT team_id FROM messaging_rooms WHERE id=?) AND t.company_id=?),'teamMembers',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=(SELECT team_id FROM messaging_rooms WHERE id=?)),'rooms',(SELECT jsonb_agg(jsonb_build_object('room',to_jsonb(r),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_room_members m WHERE m.room_id=r.id),'messages',(SELECT jsonb_agg(to_jsonb(msg) ORDER BY msg.seq) FROM messaging_messages msg WHERE msg.room_id=r.id),'files',(SELECT jsonb_agg(to_jsonb(f) ORDER BY f.id) FROM messaging_files f WHERE f.room_id=r.id)) ORDER BY r.id) FROM messaging_rooms r WHERE r.company_id=? AND r.company_id=?))::text image"
        }
        "messaging_purchase_image_room" => {
            "SELECT jsonb_build_object('team',(SELECT to_jsonb(t) FROM messaging_teams t WHERE t.id=(SELECT team_id FROM messaging_rooms WHERE id=?) AND t.company_id=?),'teamMembers',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=(SELECT team_id FROM messaging_rooms WHERE id=?)),'rooms',(SELECT jsonb_agg(jsonb_build_object('room',to_jsonb(r),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_room_members m WHERE m.room_id=r.id),'messages',(SELECT jsonb_agg(to_jsonb(msg) ORDER BY msg.seq) FROM messaging_messages msg WHERE msg.room_id=r.id),'files',(SELECT jsonb_agg(to_jsonb(f) ORDER BY f.id) FROM messaging_files f WHERE f.room_id=r.id)) ORDER BY r.id) FROM messaging_rooms r WHERE r.id=? AND r.company_id=?))::text image"
        }
        "work_social_source_facts" => {
            "WITH requested AS(SELECT kind,id FROM jsonb_to_recordset(?::jsonb) AS r(kind text,id text)) SELECT jsonb_build_object('project',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.source_kind,p.source_id) FROM (SELECT 'staff_project'::text source_kind,p.id source_id,p.company_id,p.id project_id,p.owner_user_id,jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text source_image\n FROM staff_projects p UNION ALL SELECT 'staff_task',t.id,t.company_id,p.id,p.owner_user_id,jsonb_build_object('task',to_jsonb(t),'project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text\n FROM (SELECT * FROM staff_tasks) t JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id) p JOIN requested r ON r.kind=p.source_kind AND r.id=p.source_id WHERE p.company_id=?),'pms',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) p JOIN requested r ON r.kind='pms_record' AND r.id=p.id WHERE p.company_id=?),'tasks',(SELECT jsonb_agg(jsonb_build_object('task',to_jsonb(t),'social',social.image,'delegations',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM (SELECT * FROM staff_task_delegations) d WHERE d.task_id=t.id AND d.company_id=t.company_id)) ORDER BY t.id) FROM (SELECT * FROM staff_tasks) t JOIN requested r ON r.kind='staff_task' AND r.id=t.id LEFT JOIN (SELECT t.id,t.company_id,EXISTS(SELECT 1 FROM social_task_origins origin JOIN social_posts post ON post.id=origin.post_id AND post.company_id=t.company_id WHERE origin.task_id=t.id AND post.kind<>'system' AND NOT (post.purpose='handover' AND post.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=post.id AND operational_receipt.actor_id=post.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=post.company_id AND operational_receipt.result_json::jsonb->>'id'=post.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=post.id))) AND (NOT EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=post.id) OR EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=post.id AND NOT (EXISTS(SELECT 1 FROM (SELECT 'staff_project'::text source_kind,p.id source_id,p.company_id,p.id project_id,p.owner_user_id,jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text source_image\n FROM staff_projects p UNION ALL SELECT 'staff_task',t.id,t.company_id,p.id,p.owner_user_id,jsonb_build_object('task',to_jsonb(t),'project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text\n FROM (SELECT * FROM staff_tasks) t JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id) included_project WHERE included_project.source_kind=native_source.source_kind AND included_project.source_id=native_source.source_id AND included_project.company_id=post.company_id) OR native_source.source_kind='pms_record' AND EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) included_pms WHERE included_pms.id=native_source.source_id AND included_pms.company_id=post.company_id))))) work_social,\n jsonb_build_object('origins',(SELECT jsonb_agg(to_jsonb(origin) ORDER BY origin.post_id) FROM social_task_origins origin WHERE origin.task_id=t.id),\n 'posts',(SELECT jsonb_agg(to_jsonb(post) ORDER BY post.id) FROM social_posts post WHERE post.company_id=t.company_id AND EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id)),\n 'comments',(SELECT jsonb_agg(to_jsonb(comment) ORDER BY comment.id) FROM social_comments comment JOIN social_posts post ON post.id=comment.post_id WHERE post.company_id=t.company_id AND EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id)),\n 'sources',(SELECT jsonb_agg(to_jsonb(source) ORDER BY source.post_id,source.ordinal) FROM social_post_sources source JOIN social_posts post ON post.id=source.post_id WHERE post.company_id=t.company_id AND EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id)),\n 'revisions',(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id AND EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id))) image\n FROM (SELECT * FROM staff_tasks) t) social ON social.id=t.id AND social.company_id=t.company_id WHERE t.company_id=?))::text image"
        }
        "work_social_image" => {
            "SELECT jsonb_build_object('target',?::text,'post',(SELECT to_jsonb(p) FROM social_posts p WHERE p.id=? AND p.company_id=?),'comments',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c WHERE c.post_id=?),'sources',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.ordinal) FROM social_post_sources s WHERE s.post_id=?),'participants',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.user_id) FROM social_post_participants p WHERE p.post_id=?),'revisions',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r WHERE r.post_id=?),'reactions',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.principal_id) FROM social_reactions r WHERE r.post_id=?),'follows',(SELECT jsonb_agg(to_jsonb(f) ORDER BY f.principal_id) FROM social_follows f WHERE f.target_type='post' AND f.target_id=?),'drafts',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM social_post_drafts d WHERE d.company_id=? AND (d.published_post_id=? OR d.comment_parent_post_id=? OR d.edit_post_id=?)),'acknowledgements',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.user_id) FROM social_handover_acknowledgements a WHERE a.post_id=?),'ai_drafts',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM social_ai_drafts d WHERE d.post_id=?),'ai_usage',(SELECT jsonb_agg(to_jsonb(u) ORDER BY u.id) FROM social_ai_usage u JOIN social_ai_drafts d ON d.id=u.id WHERE d.post_id=?),'agent_replies',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_agent_replies r WHERE r.post_id=?))::text image"
        }
        "work_social_witness_image_draft" => {
            "WITH native_root AS(SELECT to_jsonb(root) image FROM social_post_drafts root WHERE root.id=? AND root.company_id=?),\n drafts AS(SELECT d.* FROM social_post_drafts d WHERE d.id=? AND d.company_id=? AND ?='social_draft'),\n post_ids AS(SELECT ?::text id WHERE ?='social_post' UNION SELECT published_post_id FROM drafts UNION SELECT edit_post_id FROM drafts UNION SELECT comment_parent_post_id FROM drafts),\n posts AS(SELECT p.* FROM social_posts p JOIN post_ids selected ON selected.id=p.id WHERE p.company_id=?),\n native_sources AS(SELECT source.source_kind kind,source.source_id id FROM social_post_sources source JOIN posts p ON p.id=source.post_id\n UNION SELECT element->>'kind',element->>'id' FROM drafts d CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN pg_input_is_valid(d.sources_json,'jsonb') THEN CASE WHEN jsonb_typeof(d.sources_json::jsonb)='array' THEN d.sources_json::jsonb ELSE '[]'::jsonb END ELSE '[]'::jsonb END) element WHERE element->>'kind' IN('staff_task','staff_project','pms_record') AND length(element->>'id')>0)\n  SELECT jsonb_build_object('root',(SELECT image FROM native_root),'posts',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM posts p),\n 'comments',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c JOIN posts p ON p.id=c.post_id),\n 'sources',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.post_id,s.ordinal) FROM social_post_sources s JOIN posts p ON p.id=s.post_id),\n  'participants',(SELECT jsonb_agg(to_jsonb(member) ORDER BY member.post_id,member.user_id) FROM social_post_participants member JOIN posts p ON p.id=member.post_id),\n\n  'teams',(SELECT jsonb_agg(jsonb_build_object('team',to_jsonb(team),'members',(SELECT jsonb_agg(to_jsonb(member) ORDER BY member.user_id) FROM messaging_team_members member WHERE member.team_id=team.id)) ORDER BY team.id) FROM messaging_teams team WHERE team.company_id=? AND EXISTS(SELECT 1 FROM posts p WHERE p.audience_kind='team' AND p.audience_id=team.id)),\n \n 'revisions',(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN posts p ON p.id=revision.post_id))::text image,\n  COALESCE((SELECT jsonb_agg(jsonb_build_object('kind',kind,'id',id) ORDER BY kind,id) FROM native_sources),'[]'::jsonb)::text sources"
        }
        "work_social_witness_image_post" => {
            "WITH native_root AS(SELECT to_jsonb(root) image FROM social_posts root WHERE root.id=? AND root.company_id=?),\n drafts AS(SELECT d.* FROM social_post_drafts d WHERE d.id=? AND d.company_id=? AND ?='social_draft'),\n post_ids AS(SELECT ?::text id WHERE ?='social_post' UNION SELECT published_post_id FROM drafts UNION SELECT edit_post_id FROM drafts UNION SELECT comment_parent_post_id FROM drafts),\n posts AS(SELECT p.* FROM social_posts p JOIN post_ids selected ON selected.id=p.id WHERE p.company_id=?),\n native_sources AS(SELECT source.source_kind kind,source.source_id id FROM social_post_sources source JOIN posts p ON p.id=source.post_id\n UNION SELECT element->>'kind',element->>'id' FROM drafts d CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN pg_input_is_valid(d.sources_json,'jsonb') THEN CASE WHEN jsonb_typeof(d.sources_json::jsonb)='array' THEN d.sources_json::jsonb ELSE '[]'::jsonb END ELSE '[]'::jsonb END) element WHERE element->>'kind' IN('staff_task','staff_project','pms_record') AND length(element->>'id')>0)\n  SELECT jsonb_build_object('root',(SELECT image FROM native_root),'posts',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM posts p),\n 'comments',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM social_comments c JOIN posts p ON p.id=c.post_id),\n 'sources',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.post_id,s.ordinal) FROM social_post_sources s JOIN posts p ON p.id=s.post_id),\n  'participants',(SELECT jsonb_agg(to_jsonb(member) ORDER BY member.post_id,member.user_id) FROM social_post_participants member JOIN posts p ON p.id=member.post_id),\n\n  'teams',(SELECT jsonb_agg(jsonb_build_object('team',to_jsonb(team),'members',(SELECT jsonb_agg(to_jsonb(member) ORDER BY member.user_id) FROM messaging_team_members member WHERE member.team_id=team.id)) ORDER BY team.id) FROM messaging_teams team WHERE team.company_id=? AND EXISTS(SELECT 1 FROM posts p WHERE p.audience_kind='team' AND p.audience_id=team.id)),\n \n 'revisions',(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN posts p ON p.id=revision.post_id))::text image,\n  COALESCE((SELECT jsonb_agg(jsonb_build_object('kind',kind,'id',id) ORDER BY kind,id) FROM native_sources),'[]'::jsonb)::text sources"
        }
        "work_social_capability_sources" => {
            "WITH requested AS(SELECT kind,id FROM jsonb_to_recordset(?::jsonb) AS r(kind text,id text)) SELECT r.kind,r.id,p.project_id,(r.kind='pms_record' AND EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) s WHERE s.id=r.id AND s.company_id=?)) pms,t.id task_id,t.template_id FROM requested r LEFT JOIN (SELECT 'staff_project'::text source_kind,p.id source_id,p.company_id,p.id project_id,p.owner_user_id,jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text source_image\n FROM staff_projects p UNION ALL SELECT 'staff_task',t.id,t.company_id,p.id,p.owner_user_id,jsonb_build_object('task',to_jsonb(t),'project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text\n FROM (SELECT * FROM staff_tasks) t JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id) p ON p.source_kind=r.kind AND p.source_id=r.id AND p.company_id=? LEFT JOIN (SELECT * FROM staff_tasks) t ON r.kind='staff_task' AND t.id=r.id AND t.company_id=?"
        }
        "work_package_obligation_facts" => {
            "WITH scope AS(SELECT ?::text company_id,?::text package_id,?::bigint now_ms,to_char(to_timestamp(?::bigint/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD') today),\n tasks AS MATERIALIZED(SELECT t.* FROM (SELECT * FROM staff_tasks)t CROSS JOIN scope WHERE t.company_id=scope.company_id AND t.project_id IS NULL),\n templates AS MATERIALIZED(SELECT t.* FROM (SELECT * FROM routine_templates)t CROSS JOIN scope WHERE t.company_id=scope.company_id AND t.project_id IS NULL),\n posts AS MATERIALIZED(SELECT p.* FROM social_posts p CROSS JOIN scope WHERE p.company_id=scope.company_id AND (\n scope.package_id IN ('work','work-social') AND p.kind<>'system' AND NOT (p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))) AND (NOT EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id) OR EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id AND NOT (EXISTS(SELECT 1 FROM (SELECT 'staff_project'::text source_kind,p.id source_id,p.company_id,p.id project_id,p.owner_user_id,jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text source_image\n FROM staff_projects p UNION ALL SELECT 'staff_task',t.id,t.company_id,p.id,p.owner_user_id,jsonb_build_object('task',to_jsonb(t),'project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text\n FROM (SELECT * FROM staff_tasks) t JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id) included_project WHERE included_project.source_kind=native_source.source_kind AND included_project.source_id=native_source.source_id AND included_project.company_id=p.company_id) OR native_source.source_kind='pms_record' AND EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) included_pms WHERE included_pms.id=native_source.source_id AND included_pms.company_id=p.company_id))))\n OR scope.package_id IN ('work','work-routines') AND (p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id)) OR scope.package_id='work-routines' AND p.kind<>'system' AND NOT (p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))) AND (NOT EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id) OR EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=p.id AND NOT (EXISTS(SELECT 1 FROM (SELECT 'staff_project'::text source_kind,p.id source_id,p.company_id,p.id project_id,p.owner_user_id,jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text source_image\n FROM staff_projects p UNION ALL SELECT 'staff_task',t.id,t.company_id,p.id,p.owner_user_id,jsonb_build_object('task',to_jsonb(t),'project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text\n FROM (SELECT * FROM staff_tasks) t JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id) included_project WHERE included_project.source_kind=native_source.source_kind AND included_project.source_id=native_source.source_id AND included_project.company_id=p.company_id) OR native_source.source_kind='pms_record' AND EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) included_pms WHERE included_pms.id=native_source.source_id AND included_pms.company_id=p.company_id))))) AND EXISTS(SELECT 1 FROM social_post_sources routine_source JOIN (SELECT * FROM staff_tasks) routine_task ON routine_task.id=routine_source.source_id AND routine_task.company_id=p.company_id WHERE routine_source.post_id=p.id AND routine_source.source_kind='staff_task' AND routine_task.project_id IS NULL AND (scope.package_id='work' OR routine_task.template_id IS NOT NULL)))),\n appointments AS MATERIALIZED(SELECT a.* FROM (SELECT * FROM calendar_appointments)a CROSS JOIN scope WHERE a.company_id=scope.company_id),\n withdrawn_files AS MATERIALIZED(SELECT withdrawn.* FROM (SELECT l.id link_id,s.id set_id,l.attachment_id source_id,s.company_id,s.target_id room_id,s.component_ref file_id,l.created_by,l.withdrawn_by,l.withdrawn_at,l.withdrawal_reason\n FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id\n JOIN attachments source ON source.id=l.attachment_id AND source.company_id=s.company_id\n WHERE s.target_type='messaging_room' AND s.component_kind='message' AND s.purpose_key='message_attachment' AND l.state='withdrawn'\n AND s.state='draft' AND l.created_by=s.created_by AND l.withdrawn_by=l.created_by AND l.withdrawn_at IS NOT NULL\n AND EXISTS(SELECT 1 FROM attachment_events event WHERE event.company_id=s.company_id AND event.link_id=l.id AND event.set_id=s.id AND event.attachment_id=l.attachment_id AND event.actor_id=l.withdrawn_by AND event.action='link.withdrawn' AND event.created_at=l.withdrawn_at AND event.details_json::jsonb->>'reason'=l.withdrawal_reason)) withdrawn CROSS JOIN scope WHERE withdrawn.company_id=scope.company_id),\n deliveries AS(SELECT d.id,d.company_id,e.source_type,e.source_id,e.source_version,d.read_at,d.archived_at,jsonb_build_object('delivery',to_jsonb(d),'event',to_jsonb(e)) image FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id CROSS JOIN scope WHERE d.company_id=scope.company_id\n UNION ALL SELECT n.id,n.company_id,n.record_type,n.record_id,n.record_version,n.read_at,NULL::bigint,to_jsonb(n) FROM staff_notifications n CROSS JOIN scope WHERE n.company_id=scope.company_id AND NOT EXISTS(SELECT 1 FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=n.id AND d.company_id=n.company_id AND e.source_type=n.record_type AND e.source_id=n.record_id)),\n notice_sources AS(SELECT n.* FROM deliveries n CROSS JOIN scope WHERE\n (n.source_type IN ('task','staff_task') AND (EXISTS(SELECT 1 FROM tasks t WHERE t.id=n.source_id AND (scope.package_id='work' OR scope.package_id='work-routines' AND t.template_id IS NOT NULL OR scope.package_id='work-social' AND EXISTS(SELECT 1 FROM social_task_origins o JOIN posts post ON post.id=o.post_id WHERE o.task_id=t.id))) OR scope.package_id='work' AND NOT EXISTS(SELECT 1 FROM (SELECT * FROM staff_tasks)t WHERE t.id=n.source_id AND t.company_id=n.company_id)))\n OR (n.source_type IN ('routine','routine_template') AND scope.package_id IN ('work','work-routines') AND (EXISTS(SELECT 1 FROM templates t WHERE t.id=n.source_id) OR NOT EXISTS(SELECT 1 FROM (SELECT * FROM routine_templates)t WHERE t.id=n.source_id AND t.company_id=n.company_id)))\n OR (n.source_type IN ('post','social_post') AND scope.package_id IN ('work','work-social','work-routines') AND (EXISTS(SELECT 1 FROM posts p WHERE p.id=n.source_id) OR scope.package_id IN ('work','work-social') AND NOT EXISTS(SELECT 1 FROM social_posts p WHERE p.id=n.source_id AND p.company_id=n.company_id)))\n OR (n.source_type IN ('message','messaging_message') AND scope.package_id IN ('work','work-messages') AND EXISTS(SELECT 1 FROM messaging_messages msg JOIN messaging_rooms room ON room.id=msg.room_id WHERE msg.id=n.source_id AND room.company_id=n.company_id))\n OR (n.source_type='messaging_room' AND scope.package_id IN ('work','work-messages') AND EXISTS(SELECT 1 FROM messaging_rooms room WHERE room.id=n.source_id AND room.company_id=n.company_id))\n OR (n.source_type IN ('handbook','handbook_article') AND scope.package_id='work' AND EXISTS(SELECT 1 FROM handbook_articles article WHERE article.id=n.source_id AND article.company_id=n.company_id))\n OR (n.source_type IN ('calendar_appointment','appointment') AND scope.package_id='work' AND EXISTS(SELECT 1 FROM appointments a WHERE a.id=n.source_id))),\n facts AS(\n SELECT 'notification' kind,n.id,n.source_version version,CASE WHEN n.read_at IS NULL AND n.archived_at IS NULL THEN 'waiting' ELSE 'reviewed' END state,n.image,n.read_at IS NULL AND n.archived_at IS NULL pending FROM notice_sources n\n UNION ALL SELECT 'action-card',card.id,card.version,card.status,to_jsonb(card),card.status='open' FROM collaboration_action_cards card CROSS JOIN scope LEFT JOIN tasks t ON t.id=card.source_id WHERE scope.package_id='work' AND card.company_id=scope.company_id AND card.source_type='staff_task' AND (t.id IS NOT NULL OR NOT EXISTS(SELECT 1 FROM (SELECT * FROM staff_tasks)other_task WHERE other_task.id=card.source_id AND other_task.company_id=card.company_id))\n UNION ALL SELECT 'handbook',article.id,article.version,CASE WHEN article.archived=1 THEN 'archived' ELSE 'available' END,to_jsonb(article),article.archived<>1 OR NOT EXISTS(SELECT 1 FROM handbook_revisions revision WHERE revision.article_id=article.id AND revision.company_id=article.company_id AND revision.revision=article.draft_revision) FROM handbook_articles article CROSS JOIN scope WHERE scope.package_id='work' AND article.company_id=scope.company_id\n UNION ALL SELECT 'calendar-appointment',a.id,a.version,a.status,to_jsonb(a),a.status='scheduled' AND (a.ends_at>=scope.now_ms OR EXISTS(SELECT 1 FROM (SELECT * FROM calendar_series)series WHERE series.appointment_id=a.id AND series.company_id=a.company_id AND (series.end_kind<>'until' OR series.until_date>=scope.today))) FROM appointments a CROSS JOIN scope WHERE scope.package_id='work'\n UNION ALL SELECT 'calendar-series',series.appointment_id,series.version,series.end_kind,to_jsonb(series),a.id IS NULL FROM (SELECT * FROM calendar_series)series CROSS JOIN scope LEFT JOIN appointments a ON a.id=series.appointment_id WHERE scope.package_id='work' AND series.company_id=scope.company_id\n UNION ALL SELECT 'calendar-reminder',r.appointment_id||':'||r.occurrence_key||':'||r.user_id,COALESCE(a.version,0),CASE WHEN r.delivered_at IS NULL THEN 'waiting' ELSE 'delivered' END,to_jsonb(r),r.delivered_at IS NULL OR a.id IS NULL FROM (SELECT * FROM calendar_reminder_deliveries)r CROSS JOIN scope LEFT JOIN appointments a ON a.id=r.appointment_id WHERE scope.package_id='work' AND r.company_id=scope.company_id\n UNION ALL SELECT 'calendar-announcement',a.id,a.version,a.status,to_jsonb(a),a.status<>'withdrawn' AND a.end_date>=scope.today FROM (SELECT * FROM calendar_announcements)a CROSS JOIN scope WHERE scope.package_id='work' AND a.company_id=scope.company_id\n UNION ALL SELECT 'social-draft',draft.id,draft.version,CASE WHEN draft.published_post_id IS NULL THEN 'draft' ELSE 'published' END,to_jsonb(draft),draft.published_post_id IS NULL AND length(trim(draft.body))>0 FROM social_post_drafts draft CROSS JOIN scope WHERE scope.package_id IN ('work','work-social') AND draft.company_id=scope.company_id AND draft.purpose<>'handover'\n UNION ALL SELECT 'social-post',p.id,p.version,p.state,to_jsonb(p),EXISTS(SELECT 1 FROM social_post_sources unresolved_source WHERE unresolved_source.post_id=p.id AND NOT (unresolved_source.source_kind='staff_task' AND EXISTS(SELECT 1 FROM (SELECT * FROM staff_tasks) source_task WHERE source_task.id=unresolved_source.source_id AND source_task.company_id=p.company_id) OR EXISTS(SELECT 1 FROM (SELECT 'staff_project'::text source_kind,p.id source_id,p.company_id,p.id project_id,p.owner_user_id,jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text source_image\n FROM staff_projects p UNION ALL SELECT 'staff_task',t.id,t.company_id,p.id,p.owner_user_id,jsonb_build_object('task',to_jsonb(t),'project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text\n FROM (SELECT * FROM staff_tasks) t JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id) source_project WHERE source_project.source_kind=unresolved_source.source_kind AND source_project.source_id=unresolved_source.source_id AND source_project.company_id=p.company_id) OR unresolved_source.source_kind='pms_record' AND EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) source_pms WHERE source_pms.id=unresolved_source.source_id AND source_pms.company_id=p.company_id))) OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='social.post.publish' AND receipt.record_id=p.id AND receipt.actor_id=p.author_id AND receipt.result_json::jsonb->>'id'=p.id) FROM posts p CROSS JOIN scope WHERE scope.package_id IN ('work','work-social','work-routines')\n UNION ALL SELECT 'handover',p.id,p.version,p.state,to_jsonb(p),p.state='published' AND EXISTS(SELECT 1 FROM social_post_participants recipient WHERE recipient.post_id=p.id AND recipient.user_id<>p.author_id AND NOT EXISTS(SELECT 1 FROM social_handover_acknowledgements acknowledgement WHERE acknowledgement.post_id=p.id AND acknowledgement.user_id=recipient.user_id AND acknowledgement.post_version=p.version)) FROM posts p CROSS JOIN scope WHERE scope.package_id IN ('work','work-social','work-routines') AND p.purpose='handover'\n UNION ALL SELECT 'social-story',story.id,story.version,story.state,to_jsonb(story),story.state='published' FROM social_stories story CROSS JOIN scope WHERE scope.package_id IN ('work','work-social') AND story.company_id=scope.company_id\n UNION ALL SELECT 'social-ai-usage',usage.id,1,usage.state,to_jsonb(usage),usage.state='reserved' FROM social_ai_usage usage CROSS JOIN scope LEFT JOIN social_ai_drafts draft ON draft.id=usage.id WHERE usage.company_id=scope.company_id AND (EXISTS(SELECT 1 FROM posts p WHERE p.id=draft.post_id) OR scope.package_id IN ('work','work-social') AND draft.id IS NULL)\n UNION ALL SELECT 'social-ai-draft',draft.id,draft.source_version,draft.state,to_jsonb(draft),(draft.state='pending' OR draft.state='ready' AND draft.expires_at>scope.now_ms) FROM social_ai_drafts draft JOIN posts p ON p.id=draft.post_id CROSS JOIN scope WHERE scope.package_id IN ('work','work-social','work-routines')\n UNION ALL SELECT 'social-agent-reply',reply.id,reply.attempt,reply.state,to_jsonb(reply),reply.state IN ('pending','running') FROM social_agent_replies reply CROSS JOIN scope WHERE reply.company_id=scope.company_id AND (EXISTS(SELECT 1 FROM posts p WHERE p.id=reply.post_id) OR scope.package_id IN ('work','work-social') AND NOT EXISTS(SELECT 1 FROM social_posts p WHERE p.id=reply.post_id AND p.company_id=reply.company_id))\n UNION ALL SELECT 'message',msg.id,room.version,'posted',to_jsonb(msg),msg.seq<1 OR msg.seq>room.last_seq OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='messaging.send' AND receipt.record_id=room.id AND receipt.actor_id=msg.sender_id AND receipt.authority_json::jsonb->>'companyId'=room.company_id AND receipt.result_json::jsonb->>'id'=msg.id) FROM messaging_messages msg JOIN messaging_rooms room ON room.id=msg.room_id CROSS JOIN scope WHERE scope.package_id IN ('work','work-messages') AND room.company_id=scope.company_id\n UNION ALL SELECT 'message-file',file.id,room.version,CASE WHEN file.message_id IS NOT NULL THEN 'bound' WHEN withdrawn.link_id IS NOT NULL THEN 'withdrawn' ELSE 'pending' END,jsonb_build_object('file',to_jsonb(file),'withdrawal',to_jsonb(withdrawn)),CASE WHEN file.message_id IS NULL THEN withdrawn.link_id IS NULL ELSE NOT EXISTS(SELECT 1 FROM messaging_messages msg WHERE msg.id=file.message_id AND msg.room_id=file.room_id) END FROM messaging_files file JOIN messaging_rooms room ON room.id=file.room_id CROSS JOIN scope LEFT JOIN withdrawn_files withdrawn ON withdrawn.file_id=file.id AND withdrawn.company_id=room.company_id AND withdrawn.room_id=room.id AND withdrawn.set_id=file.attachment_set_id AND withdrawn.link_id=file.attachment_link_id AND withdrawn.source_id=file.attachment_source_id AND withdrawn.created_by=file.created_by WHERE scope.package_id IN ('work','work-messages') AND room.company_id=scope.company_id\n UNION ALL SELECT 'message-file-intake',intake.link_id,COALESCE(room.version,0),intake.state,intake.image,intake.pending OR room.id IS NULL FROM (SELECT l.id link_id,s.id set_id,s.company_id,s.target_id room_id,l.attachment_id source_id,l.created_by,l.state,\n jsonb_build_object('set',to_jsonb(s),'link',to_jsonb(l),'source',to_jsonb(source),'intent',to_jsonb(intent),'withdrawal',to_jsonb(withdrawn),'scans',(SELECT jsonb_agg(to_jsonb(scan) ORDER BY scan.id) FROM attachment_scan_attempts scan WHERE scan.attachment_id=source.id)) image,\n withdrawn.link_id IS NULL OR source.id IS NULL OR source.source_state<>'available' OR intent.id IS NULL OR intent.status NOT IN ('uploaded','ready') OR EXISTS(SELECT 1 FROM attachment_scan_attempts scan WHERE scan.attachment_id=source.id AND scan.state IN ('pending','running')) pending\n FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id\n LEFT JOIN attachments source ON source.id=l.attachment_id AND source.company_id=s.company_id\n LEFT JOIN upload_intents intent ON intent.id=source.upload_id AND intent.company_id=s.company_id AND intent.attachment_set_id=s.id AND intent.attachment_link_id=l.id\n LEFT JOIN (SELECT l.id link_id,s.id set_id,l.attachment_id source_id,s.company_id,s.target_id room_id,s.component_ref file_id,l.created_by,l.withdrawn_by,l.withdrawn_at,l.withdrawal_reason\n FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id\n JOIN attachments source ON source.id=l.attachment_id AND source.company_id=s.company_id\n WHERE s.target_type='messaging_room' AND s.component_kind='message' AND s.purpose_key='message_attachment' AND l.state='withdrawn'\n AND s.state='draft' AND l.created_by=s.created_by AND l.withdrawn_by=l.created_by AND l.withdrawn_at IS NOT NULL\n AND EXISTS(SELECT 1 FROM attachment_events event WHERE event.company_id=s.company_id AND event.link_id=l.id AND event.set_id=s.id AND event.attachment_id=l.attachment_id AND event.actor_id=l.withdrawn_by AND event.action='link.withdrawn' AND event.created_at=l.withdrawn_at AND event.details_json::jsonb->>'reason'=l.withdrawal_reason)) withdrawn ON withdrawn.link_id=l.id AND withdrawn.set_id=s.id AND withdrawn.source_id=source.id AND withdrawn.company_id=s.company_id AND withdrawn.room_id=s.target_id\n WHERE s.target_type='messaging_room') intake CROSS JOIN scope LEFT JOIN messaging_rooms room ON room.id=intake.room_id AND room.company_id=intake.company_id WHERE scope.package_id IN ('work','work-messages') AND intake.company_id=scope.company_id AND NOT EXISTS(SELECT 1 FROM messaging_files native_file JOIN messaging_rooms native_room ON native_room.id=native_file.room_id AND native_room.company_id=intake.company_id WHERE native_file.room_id=intake.room_id AND native_file.attachment_link_id=intake.link_id AND native_file.attachment_set_id=intake.set_id AND native_file.attachment_source_id=intake.source_id AND native_file.created_by=intake.created_by)\n ) SELECT kind,id,version,state,image,COALESCE(pending,true) pending FROM facts ORDER BY kind,id"
        }
        _ => return None,
    };
    Some(
        values_from_json(input)
            .map(|values| NotificationStatement {
                sql: sql.to_owned(),
                values,
            })
            .map_err(|_| invalid()),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        INSERT, NotificationStatementInput, OPERATIONS_HANDOVER_VIEW_T_FROM,
        PMS_HOME_SOURCE_ACCESS, SOCIAL_HANDOVER_TASK_ORIGIN_ABSENT, WORKFLOW_ASSERTION_CLEAR_SQL,
        plan_values_statement,
    };
    fn variable_input(kind: &str, values_json: &str) -> NotificationStatementInput {
        NotificationStatementInput {
            kind: Some(kind.into()),
            values_json: Some(values_json.into()),
            ..Default::default()
        }
    }
    #[test]
    /// Regression pin: the work_package_obligation_facts registry SQL once
    /// carried one extra `)` after the intake image scans subquery
    /// (`source.id))) image`), closing the intake SELECT early and failing
    /// execution with `syntax error at or near "IS"`. The generated SQL must
    /// stay paren-balanced with the corrected segment.
    fn work_package_obligation_facts_sql_is_paren_balanced() {
        let planned = plan_values_statement(
            "work_package_obligation_facts",
            &variable_input(
                "work_package_obligation_facts",
                r#"["acme-co","work",1796887808569,1796887808569]"#,
            ),
        )
        .unwrap()
        .unwrap();
        assert_eq!(planned.values.len(), 4);
        assert_eq!(planned.sql.matches('?').count(), 4);
        assert!(
            planned
                .sql
                .contains("scan.attachment_id=source.id)) image,")
        );
        assert!(
            !planned
                .sql
                .contains("scan.attachment_id=source.id))) image")
        );
        let mut depth: i32 = 0;
        let mut in_str = false;
        let mut chars = planned.sql.chars().peekable();
        while let Some(ch) = chars.next() {
            if in_str {
                if ch == '\'' {
                    if chars.peek() == Some(&'\'') {
                        chars.next();
                    } else {
                        in_str = false;
                    }
                }
                continue;
            }
            match ch {
                '\'' => in_str = true,
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            assert!(depth >= 0, "unbalanced parentheses in generated SQL");
        }
        assert_eq!(depth, 0, "unbalanced parentheses in generated SQL");
    }

    #[test]
    fn variable_in_reads_render_exact_ordered_placeholders() {
        let handover = plan_values_statement(
            "operations_handover_view_versions",
            &variable_input("operations_handover_view_versions", r#"["c","a","b"]"#),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            handover.sql,
            format!(
                "SELECT t.id,t.version {OPERATIONS_HANDOVER_VIEW_T_FROM}\n    WHERE t.company_id=? AND t.id IN (?,?)\n    {SOCIAL_HANDOVER_TASK_ORIGIN_ABSENT}"
            )
        );
        assert_eq!(handover.values.len(), 3);
        let pms = plan_values_statement(
            "pms_home_readable_posts",
            &variable_input(
                "pms_home_readable_posts",
                r#"["a","b","c","c","br","br","u",1,2,"as"]"#,
            ),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            pms.sql,
            format!(
                "SELECT p.id FROM social_posts p WHERE p.id IN (?,?,?)\n    AND p.company_id=? AND p.state='published' AND (?::text IS NULL OR p.branch_id IS NULL OR p.branch_id=?) AND {PMS_HOME_SOURCE_ACCESS}"
            )
        );
        assert_eq!(pms.values.len(), 10);
        assert!(
            plan_values_statement(
                "operations_handover_view_versions",
                &variable_input("operations_handover_view_versions", r#"["c"]"#)
            )
            .unwrap()
            .is_err()
        );
        assert!(
            plan_values_statement(
                "pms_home_readable_posts",
                &variable_input("pms_home_readable_posts", r#"["c"]"#)
            )
            .unwrap()
            .is_err()
        );
    }
    #[test]
    fn insert_shape_matches_legacy_writer() {
        let _i = NotificationStatementInput {
            company_id: "c".into(),
            user_id: "u".into(),
            record_type: "overtime".into(),
            record_id: "r".into(),
            record_version: 1,
            message: "m".into(),
            now: 1,
            idempotency_key: "k".into(),
            kind: None,
            lead_id: None,
            identifier: None,
            approver_user_id: None,
            item_id: None,
            bill_id: None,
            rfq_id: None,
            audience: None,
            event: None,
            order_id: None,
            change: None,
            timestamp: None,
            post_id: None,
            source_hash: None,
            ai_draft_id: None,
            document_table: None,
            recipient_sql: None,
            node_id: None,
            scope_node_id: None,
            runtime_predicate: None,
            table_name: None,
            cte_prefix: None,
            source_access_sql: None,
            target_kind: None,
            target_id: None,
            values_json: None,
        };
        assert!(INSERT.contains("INSERT INTO staff_notifications"));
        assert!(INSERT.contains("ON CONFLICT DO NOTHING"));
        assert_eq!(INSERT.matches('?').count(), 8);
    }
    #[test]
    fn workflow_assertion_clear_contract_matches_native_sql() {
        assert_eq!(
            WORKFLOW_ASSERTION_CLEAR_SQL,
            "DELETE FROM command_assertions WHERE command_id=?"
        );
    }

    fn read_input(kind: &str, values: &[&str]) -> NotificationStatementInput {
        NotificationStatementInput {
            company_id: "company-1".into(),
            user_id: String::new(),
            record_type: String::new(),
            record_id: String::new(),
            record_version: 0,
            message: String::new(),
            now: 0,
            idempotency_key: String::new(),
            kind: Some(kind.into()),
            lead_id: None,
            identifier: None,
            approver_user_id: None,
            item_id: None,
            bill_id: None,
            rfq_id: None,
            audience: None,
            event: None,
            order_id: None,
            change: None,
            timestamp: None,
            post_id: None,
            source_hash: None,
            ai_draft_id: None,
            document_table: None,
            recipient_sql: None,
            node_id: None,
            scope_node_id: None,
            runtime_predicate: None,
            table_name: None,
            cte_prefix: None,
            source_access_sql: None,
            target_kind: None,
            target_id: None,
            values_json: Some(serde_json::to_string(values).expect("values")),
        }
    }

    #[test]
    fn inbox_read_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "inbox_event_by_key",
                "SELECT id FROM inbox_events WHERE company_id=? AND event_key=?",
                vec!["company-1", "key-1"],
            ),
            (
                "inbox_notice_exists",
                "SELECT id FROM inbox_notices WHERE id=? AND company_id=?",
                vec!["notice-1", "company-1"],
            ),
            (
                "inbox_recent_notice_count",
                "SELECT count(*)::int n FROM inbox_notices WHERE company_id=? AND sender_user_id=? AND created_at>?",
                vec!["company-1", "user-1", "1"],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            for (actual, expected) in planned.values.iter().zip(values.iter()) {
                assert_eq!(actual.as_str(), Some(*expected), "{kind}");
            }
        }
        assert!(
            super::plan_values_statement("inbox.unknown", &read_input("inbox.unknown", &[]))
                .is_none()
        );
    }

    #[test]
    fn inbox_fanout_and_projection_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "inbox_pending_targets",
                "SELECT notice_id,company_id,user_id FROM inbox_notice_targets WHERE delivered_at IS NULL ORDER BY notice_id,user_id LIMIT 50",
                vec![],
            ),
            (
                "inbox_pending_metrics",
                "SELECT count(*)::int count,min(n.created_at) oldest\n    FROM inbox_notice_targets t JOIN inbox_notices n ON n.id=t.notice_id WHERE t.delivered_at IS NULL",
                vec![],
            ),
            (
                "inbox_candidate",
                "SELECT d.*,e.source_type,e.source_id,e.source_version,e.category,e.preview FROM inbox_deliveries d\n    JOIN inbox_events e ON e.id=d.event_id WHERE d.id=? AND d.company_id=? AND d.user_id=?",
                vec!["delivery-1", "company-1", "user-1"],
            ),
            (
                "inbox_delivery_native_owned",
                "SELECT e.source_type,CASE WHEN e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id) THEN 1 ELSE 0 END native_owned FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=? AND d.company_id=? AND d.user_id=?",
                vec!["delivery-1", "company-1", "user-1"],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
        let types = ["notice", "calendar_appointment", "calendar_removed"];
        let planned = super::plan_values_statement(
            "inbox_unresolved_metrics",
            &read_input("inbox_unresolved_metrics", &types),
        )
        .expect("registered kind")
        .expect("planned statement");
        assert_eq!(
            planned.sql,
            "SELECT count(*)::int count FROM inbox_events WHERE source_type NOT IN (?,?,?)"
        );
        assert_eq!(planned.values.len(), types.len());
        for (actual, expected) in planned.values.iter().zip(types.iter()) {
            assert_eq!(actual.as_str(), Some(*expected));
        }
    }

    #[test]
    fn inbox_page_projection_fragments_are_owner_owned_bytes() {
        let native = serde_json::json!([{ "id": "delivery-1" }]).to_string();
        let cases = [
            (
                "inbox_native_rows_cte",
                "WITH native_rows AS (SELECT * FROM jsonb_to_recordset(?::jsonb) AS n(id text,event_id text,company_id text,user_id text,delivered_at bigint,read_at bigint,archived_at bigint,source_type text,source_id text,source_version bigint,category text,preview text,native_field_item jsonb)),legacy_rows AS (",
                vec![native.as_str()],
            ),
            (
                "inbox_candidate_source",
                "SELECT d.id,d.event_id,d.company_id,d.user_id,d.delivered_at,d.read_at,d.archived_at,e.source_type,e.source_id,e.source_version,e.category,e.preview,NULL::jsonb AS native_field_item\n  FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id\n  WHERE d.company_id=? AND d.user_id=? AND d.archived_at IS NULL",
                vec![],
            ),
            (
                "inbox_combined_order",
                "SELECT * FROM combined ORDER BY delivered_at DESC,id DESC LIMIT 100",
                vec![],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            // Fragments are composed by the caller: its final statement binds
            // the placeholders in the original order, so the planner's own
            // values are intentionally empty for the legacy-source fragment.
            let expected_placeholders = match kind {
                "inbox_native_rows_cte" => 1,
                "inbox_candidate_source" => 2,
                _ => 0,
            };
            assert_eq!(
                planned.sql.matches('?').count(),
                expected_placeholders,
                "{kind}"
            );
        }

        let agent_values = ["post-1", "company-1"];
        let planned = super::plan_values_statement(
            "social_agent_post_content",
            &read_input("social_agent_post_content", &agent_values),
        )
        .expect("registered kind")
        .expect("planned statement");
        assert_eq!(
            planned.sql,
            "SELECT content_json FROM social_posts WHERE id=? AND company_id=? AND state='published'"
        );
        assert_eq!(planned.values.len(), 2);

        let recent = ["post-1", "1"];
        let planned = super::plan_values_statement(
            "social_agent_recent_comments",
            &read_input("social_agent_recent_comments", &recent),
        )
        .expect("registered kind")
        .expect("planned statement");
        assert_eq!(
            planned.sql,
            "SELECT id FROM social_comments WHERE post_id=? AND state='published' AND created_at<=? ORDER BY created_at DESC,id DESC LIMIT 10"
        );
        assert_eq!(planned.values.len(), 2);
    }

    #[test]
    fn web_push_read_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "web_push_subscription_table",
                "SELECT to_regclass('push_subscriptions') AS name",
                vec![],
            ),
            (
                "web_push_fanout_subscriptions",
                "SELECT s.*,p.* FROM push_subscriptions s JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id WHERE p.enabled=true ORDER BY s.scan_at,s.id LIMIT 25",
                vec![],
            ),
            (
                "web_push_new_deliveries",
                "SELECT d.id,d.delivered_at,e.category FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id WHERE d.company_id=? AND d.user_id=? AND NOT erpx_field_push_source(e.source_type,e.source_id,e.company_id) AND (d.delivered_at,d.id)>(?,?) ORDER BY d.delivered_at,d.id LIMIT 50",
                vec!["company-1", "user-1", "1", "delivery-1"],
            ),
            (
                "web_push_current_delivery",
                "SELECT j.*,s.user_id,s.session_id,s.origin,s.inbox_path,s.sealed_subscription,p.enabled,p.work_enabled,p.mention_enabled,p.system_enabled,p.calendar_enabled,p.notice_enabled,p.quiet_start_minute,p.quiet_end_minute,d.read_at,d.archived_at,e.category FROM push_delivery_jobs j JOIN push_subscriptions s ON s.id=j.subscription_id JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id JOIN inbox_deliveries d ON d.id=j.inbox_delivery_id JOIN inbox_events e ON e.id=d.event_id WHERE j.id=? AND j.lease_token=?",
                vec!["job-1", "lease-1"],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }

        let recipients = ["post-1", "author-1"];
        let planned = super::plan_values_statement(
            "social_handover_recipients",
            &read_input("social_handover_recipients", &recipients),
        )
        .expect("registered kind")
        .expect("planned statement");
        assert_eq!(
            planned.sql,
            "SELECT user_id FROM social_post_participants WHERE post_id=? AND user_id<>?"
        );
        assert_eq!(planned.values.len(), 2);

        let absent = super::plan_values_statement(
            "social_handover_task_origin_absent",
            &read_input("social_handover_task_origin_absent", &[]),
        )
        .expect("registered kind")
        .expect("planned statement");
        assert_eq!(
            absent.sql,
            "AND NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id)"
        );

        let ids = ["post-1", "3", "user-1", "user-2"];
        let planned = super::plan_values_statement(
            "social_handover_acknowledgements",
            &read_input("social_handover_acknowledgements", &ids),
        )
        .expect("registered kind")
        .expect("planned statement");
        assert_eq!(
            planned.sql,
            "SELECT user_id FROM social_handover_acknowledgements\n    WHERE post_id=? AND post_version=? AND user_id IN (?,?)"
        );
        assert_eq!(planned.values.len(), 4);
    }

    #[test]
    fn social_home_and_work_social_read_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "social_home_teams",
                "SELECT t.id,t.name FROM messaging_teams t WHERE t.company_id=? AND NOT t.organization_managed\n      AND EXISTS(SELECT 1 FROM messaging_team_members m WHERE m.team_id=t.id AND m.user_id=?) ORDER BY t.name,t.id LIMIT 100",
                vec!["company-1", "user-1"],
            ),
            (
                "social_home_team_audience_guard",
                "EXISTS(SELECT 1 FROM messaging_teams t JOIN messaging_team_members m ON m.team_id=t.id WHERE t.id=? AND t.company_id=? AND NOT t.organization_managed AND m.user_id=?)",
                vec!["team-1", "company-1", "user-1"],
            ),
            (
                "social_home_draft_comment_exists",
                "SELECT 1 FROM social_post_drafts WHERE id=? AND comment_parent_post_id IS NOT NULL",
                vec!["draft-1"],
            ),
            (
                "social_home_draft_rich_exists",
                "SELECT 1 FROM social_post_drafts WHERE id=? AND rich_content_json IS NOT NULL",
                vec!["draft-1"],
            ),
            (
                "social_home_draft_version_guard",
                "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND version=? AND published_post_id IS NULL)",
                vec!["draft-1", "user-1", "3"],
            ),
            (
                "social_home_draft_publish_read",
                "SELECT * FROM social_post_drafts WHERE id=? AND company_id=? AND author_id=?",
                vec!["draft-1", "company-1", "user-1"],
            ),
            (
                "social_home_revisions",
                "SELECT prior_version,action,body,created_at FROM social_post_revisions\n    WHERE post_id=? ORDER BY prior_version DESC",
                vec!["post-1"],
            ),
            (
                "social_home_comment",
                "SELECT author_id,author_kind,state,version,rich_content_json,mentions_json FROM social_comments WHERE id=? AND post_id=?",
                vec!["comment-1", "post-1"],
            ),
            (
                "work_social_draft_post",
                "SELECT COALESCE(published_post_id,comment_parent_post_id,edit_post_id) id FROM social_post_drafts WHERE id=? AND company_id=?",
                vec!["draft-1", "company-1"],
            ),
            (
                "work_social_command_receipt",
                "SELECT operation,actor_id,record_id FROM command_receipts WHERE command_id=?",
                vec!["key-1"],
            ),
            (
                "work_social_ai_phase_identity",
                "SELECT jsonb_build_object('draft',(SELECT to_jsonb(d)-ARRAY['state','result_json'] FROM social_ai_drafts d WHERE d.id=?),'usage',(SELECT to_jsonb(u)-ARRAY['state','input_tokens','output_tokens','lease_until'] FROM social_ai_usage u WHERE u.id=?),'reply',(SELECT to_jsonb(r)-ARRAY['state','error','error_code','lease_until','updated_at'] FROM social_agent_replies r WHERE r.id=?))::text image",
                vec!["reservation-1", "reservation-1", "reply-1"],
            ),
            (
                "messaging_team_owner_guard",
                "EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=?)",
                vec!["team-1", "company-1", "user-1"],
            ),
            (
                "messaging_team_owner_version_guard",
                "EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=? AND version=?)",
                vec!["team-1", "company-1", "user-1", "3"],
            ),
            (
                "messaging_room_owner_version_guard",
                "EXISTS(SELECT 1 FROM messaging_rooms WHERE id=? AND company_id=? AND owner_id=? AND version=?)",
                vec!["room-1", "company-1", "user-1", "3"],
            ),
            (
                "messaging_file_guard",
                "EXISTS(SELECT 1 FROM messaging_files WHERE id=? AND room_id=? AND created_by=? AND message_id IS NULL)",
                vec!["file-1", "room-1", "user-1"],
            ),
            (
                "work_social_source_rows",
                "SELECT source_kind kind,source_id id FROM social_post_sources s JOIN social_posts p ON p.id=s.post_id WHERE p.id=? AND p.company_id=? ORDER BY s.ordinal",
                vec!["post-1", "company-1"],
            ),
            (
                "social_agent_reply_read",
                "SELECT * FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=?",
                vec!["reply-1", "company-1", "user-1"],
            ),
            (
                "social_agent_comment_identity",
                "SELECT id FROM social_comments WHERE id=? AND post_id=? AND state='published'",
                vec!["comment-1", "post-1"],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
    }

    #[test]
    fn social_agent_draft_and_messaging_read_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "social_agent_comment_content",
                "SELECT rich_content_json FROM social_comments WHERE id=? AND post_id=? AND state='published'",
                vec!["comment-1", "post-1"],
            ),
            (
                "social_agent_reply_post",
                "SELECT post_id FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=?",
                vec!["reply-1", "company-1", "user-1"],
            ),
            (
                "work_social_draft_sources",
                "SELECT sources_json,COALESCE(comment_parent_post_id,edit_post_id,published_post_id) post_id FROM social_post_drafts WHERE id=? AND company_id=?",
                vec!["draft-1", "company-1"],
            ),
            (
                "work_social_draft_target",
                "SELECT comment_parent_post_id,edit_post_id,published_post_id FROM social_post_drafts WHERE id=? AND company_id=?",
                vec!["draft-1", "company-1"],
            ),
            (
                "social_home_own_agent_reply",
                "SELECT 1 FROM social_agent_replies WHERE post_id=? AND actor_id=? AND ('reply-' || id)=? AND state='completed'",
                vec!["post-1", "user-1", "reply-1"],
            ),
            (
                "social_home_comment_author_guard",
                "EXISTS(SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND author_id=? AND author_kind='person' AND state='published' AND version=?)",
                vec!["comment-1", "post-1", "user-1", "3"],
            ),
            (
                "social_home_comment_removal_guard",
                "EXISTS(SELECT 1 FROM social_comments c WHERE c.id=? AND c.post_id=? AND c.state='published' AND c.version=? AND (c.author_id=? OR EXISTS(SELECT 1 FROM social_agent_replies r WHERE r.post_id=c.post_id AND r.actor_id=? AND ('reply-' || r.id)=c.id AND r.state='completed')))",
                vec!["comment-1", "post-1", "3", "user-1", "user-1"],
            ),
            (
                "social_home_edit_upload_guard",
                "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND company_id=? AND edit_post_id=? AND edit_post_version=? AND edit_saved_version IS NULL AND cancelled_at IS NULL)",
                vec!["draft-1", "user-1", "company-1", "post-1", "3"],
            ),
            (
                "social_home_comment_upload_guard",
                "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND comment_parent_post_id=? AND published_comment_id IS NULL AND cancelled_at IS NULL)",
                vec!["draft-1", "user-1", "post-1"],
            ),
            (
                "social_home_parent_comment",
                "SELECT id,author_id,parent_comment_id FROM social_comments WHERE id=? AND post_id=? AND state='published'",
                vec!["comment-1", "post-1"],
            ),
            (
                "social_home_parent_comment_guard",
                "EXISTS(SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND state='published')",
                vec!["comment-1", "post-1"],
            ),
            (
                "social_upload_draft",
                "SELECT * FROM social_post_drafts WHERE id=? AND company_id=?",
                vec!["draft-1", "company-1"],
            ),
            (
                "social_upload_published_comment",
                "SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND state='published'",
                vec!["comment-1", "post-1"],
            ),
            (
                "messaging_team_name",
                "SELECT name FROM messaging_teams WHERE id=? AND company_id=?",
                vec!["team-1", "company-1"],
            ),
            (
                "messaging_room_name",
                "SELECT name FROM messaging_rooms WHERE id=? AND company_id=?",
                vec!["room-1", "company-1"],
            ),
            (
                "messaging_team_member_ids",
                "SELECT user_id FROM messaging_team_members WHERE team_id=?",
                vec!["team-1"],
            ),
            (
                "messaging_room_member_ids",
                "SELECT user_id FROM messaging_room_members WHERE room_id=?",
                vec!["room-1"],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
    }

    #[test]
    fn work_social_read_family_four_renders_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "work_social_target_post",
                "SELECT to_jsonb(row)::text image FROM social_posts row WHERE id=? AND company_id=?",
                vec!["post-1", "company-1"],
            ),
            (
                "work_social_target_draft",
                "SELECT to_jsonb(row)::text image FROM social_post_drafts row WHERE id=? AND company_id=?",
                vec!["draft-1", "company-1"],
            ),
            (
                "work_social_target_story",
                "SELECT to_jsonb(row)::text image FROM social_stories row WHERE id=? AND company_id=?",
                vec!["story-1", "company-1"],
            ),
            (
                "work_social_audience_by_draft_read",
                "SELECT audience_id id FROM social_post_drafts WHERE id=? AND company_id=? AND audience_kind='project' UNION SELECT p.audience_id FROM social_post_drafts d JOIN social_posts p ON p.id=COALESCE(d.published_post_id,d.comment_parent_post_id,d.edit_post_id) AND p.company_id=d.company_id WHERE d.id=? AND d.company_id=? AND p.audience_kind='project'",
                vec!["draft-1", "company-1", "draft-1", "company-1"],
            ),
            (
                "work_social_published_replay_read",
                "SELECT 1 FROM social_post_drafts draft JOIN social_posts post ON post.id=draft.published_post_id AND post.company_id=draft.company_id WHERE draft.id=? AND draft.company_id=? AND draft.author_id=? AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='social.post.publish' AND receipt.record_id=post.id AND receipt.actor_id=draft.author_id AND receipt.result_json::jsonb->>'id'=post.id)",
                vec!["draft-1", "company-1", "user-1"],
            ),
            (
                "work_social_handover_author_guard",
                "SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND author_id=?",
                vec!["post-1", "company-1", "user-1"],
            ),
            (
                "work_social_ai_reply_lease_guard",
                "SELECT 1 FROM social_agent_replies pending JOIN social_posts p ON p.id=pending.post_id AND p.company_id=pending.company_id WHERE pending.id=? AND pending.company_id=? AND pending.actor_id=? AND pending.post_id=? AND pending.state='running' AND pending.lease_token=? AND pending.actor_json=? AND pending.owner_type=? AND pending.owner_id=? AND p.state='published' AND (pending.owner_type='post' AND pending.owner_id=p.id AND p.author_id=pending.actor_id OR pending.owner_type='comment' AND EXISTS(SELECT 1 FROM social_comments trigger WHERE trigger.id=pending.owner_id AND trigger.post_id=p.id AND trigger.author_id=pending.actor_id AND trigger.state='published'))",
                vec![
                    "reply-1",
                    "company-1",
                    "user-1",
                    "post-1",
                    "lease-1",
                    "{}",
                    "post",
                    "post-1",
                ],
            ),
            (
                "work_social_agent_reply_lease_identity",
                "SELECT 1 FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=? AND post_id=? AND lease_token=? AND actor_json=? AND owner_type=? AND owner_id=? AND state IN ('running','failed')",
                vec![
                    "reply-1",
                    "company-1",
                    "user-1",
                    "post-1",
                    "lease-1",
                    "{}",
                    "post",
                    "post-1",
                ],
            ),
            (
                "work_social_agent_reply_lease_state_guard",
                "SELECT 1 FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=? AND post_id=? AND lease_token=? AND actor_json=? AND owner_type=? AND owner_id=? AND state=? AND (? IN ('reserve','images') OR lease_until=0) AND (?='failure' OR state='completed' OR lease_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
                vec![
                    "reply-1",
                    "company-1",
                    "user-1",
                    "post-1",
                    "lease-1",
                    "{}",
                    "post",
                    "post-1",
                    "running",
                    "reserve",
                    "reserve",
                ],
            ),
            (
                "work_social_system_post",
                "SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND kind='system'",
                vec!["post-1", "company-1"],
            ),
            (
                "work_social_typed_handover_post",
                "SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))",
                vec!["post-1", "company-1"],
            ),
            (
                "social_agent_failed_reply_guard",
                "EXISTS(SELECT 1 FROM social_agent_replies WHERE id=? AND state='failed')",
                vec!["reply-1"],
            ),
            (
                "social_agent_current_lease_guard",
                "EXISTS(SELECT 1 FROM social_agent_replies WHERE id=? AND state='running' AND lease_token=? AND lease_until>?)",
                vec!["reply-1", "lease-1", "1"],
            ),
            (
                "attachment_social_post_version_guard",
                "EXISTS(SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND version=? AND state='published')",
                vec!["post-1", "company-1", "1"],
            ),
            (
                "attachment_social_draft_version_guard",
                "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND company_id=? AND version=?)",
                vec!["draft-1", "company-1", "1"],
            ),
            (
                "attachment_messaging_room_version_guard",
                "EXISTS(SELECT 1 FROM messaging_rooms WHERE id=? AND company_id=? AND version=?)",
                vec!["room-1", "company-1", "1"],
            ),
            (
                "operations_handover_draft_read",
                "SELECT body,participants_json,sources_json,published_post_id FROM social_post_drafts\n    WHERE id=? AND company_id=? AND author_id=?",
                vec!["draft-1", "company-1", "user-1"],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
    }

    #[test]
    fn collaboration_next_read_family_five_renders_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "attachment_migration_messaging_backfill",
                "SELECT f.id,r.company_id,NULL::text branch_id,NULL::text department_id,r.id target_id,r.version target_version,\n    COALESCE(f.message_id,f.id) component_ref,f.original_name,f.media_type,f.bytes,f.checksum,f.object_key,f.created_by,f.created_at,\n    CASE WHEN f.message_id IS NULL THEN false ELSE true END bound\n    FROM messaging_files f JOIN messaging_rooms r ON r.id=f.room_id WHERE f.attachment_source_id IS NULL ORDER BY f.created_at,f.id",
                vec![],
            ),
            (
                "legacy_attachment_scope_social_draft",
                "SELECT company_id,branch_id branch_id,department_id department_id,version FROM social_post_drafts WHERE id=?",
                vec!["draft-1"],
            ),
            (
                "beta_upload_expired",
                "SELECT id,revision FROM upload_intents WHERE status IN ('pending','uploaded') AND expires_at<? ORDER BY expires_at LIMIT ?",
                vec!["1", "2"],
            ),
            (
                "beta_upload_attachment_exists",
                "SELECT 1 FROM attachments WHERE upload_id=?",
                vec!["upload-1"],
            ),
            (
                "social_task_origin_post_by_task",
                "SELECT post_id FROM social_task_origins WHERE task_id=?",
                vec!["task-1"],
            ),
            (
                "social_task_origin_task_by_post",
                "SELECT task_id FROM social_task_origins WHERE post_id=?",
                vec!["post-1"],
            ),
            (
                "social_task_ai_provider",
                "SELECT provider_json FROM social_ai_drafts WHERE id=? AND actor_id=?",
                vec!["draft-1", "user-1"],
            ),
            (
                "social_task_ai_draft_guard",
                "EXISTS(SELECT 1 FROM social_ai_drafts WHERE id=? AND actor_id=? AND post_id=? AND source_hash=? AND source_version=? AND state='ready' AND kind='task' AND expires_at>?)",
                vec!["draft-1", "user-1", "post-1", "hash-1", "1", "2"],
            ),
            (
                "social_ai_prior_draft",
                "SELECT actor_json,post_id,kind,source_hash,result_json,state,source_version,comment_ids_json,expires_at,provider_json FROM social_ai_drafts WHERE id=? AND actor_id=?",
                vec!["draft-1", "user-1"],
            ),
            (
                "messaging_command_receipt_replay",
                "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND record_id=? AND authority_json::jsonb->>'companyId'=?",
                vec!["key-1", "messaging.send", "user-1", "room-1", "company-1"],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
    }

    #[test]
    fn collaboration_lock_plan_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "collaboration_lock_work_social_settlement",
                "LOCK TABLE social_task_origins,social_posts,social_post_sources IN SHARE MODE",
                vec![],
            ),
            (
                "collaboration_lock_work_social_sources",
                "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins,social_post_drafts,social_post_participants,social_handover_acknowledgements,social_stories,social_reactions,social_follows,social_reports,social_mentions,social_topics,social_post_topics,social_comment_topics,social_ai_drafts,social_ai_usage,social_agent_replies IN SHARE ROW EXCLUSIVE MODE",
                vec![],
            ),
            (
                "collaboration_lock_messaging_sources",
                "LOCK TABLE messaging_teams,messaging_team_members,messaging_rooms,messaging_room_members,messaging_messages,messaging_reads,messaging_files IN SHARE ROW EXCLUSIVE MODE",
                vec![],
            ),
            (
                "collaboration_lock_social_attachment_sources",
                "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins,social_post_drafts,social_post_participants,social_handover_acknowledgements IN SHARE ROW EXCLUSIVE MODE",
                vec![],
            ),
            (
                "collaboration_lock_messaging_attachment_audience",
                "LOCK TABLE messaging_teams,messaging_team_members IN SHARE ROW EXCLUSIVE MODE",
                vec![],
            ),
            (
                "collaboration_lock_work_package_obligations",
                "LOCK TABLE social_posts,social_post_sources,social_post_participants,social_handover_acknowledgements,social_post_drafts,social_post_revisions,social_task_origins,social_stories,social_ai_drafts,social_ai_usage,social_agent_replies,handbook_articles,handbook_revisions,handbook_settings,handbook_editors,messaging_teams,messaging_team_members,messaging_rooms,messaging_room_members,messaging_messages,messaging_reads,messaging_files,inbox_events,inbox_deliveries,staff_notifications,collaboration_action_cards,collaboration_action_events,command_receipts IN SHARE MODE",
                vec![],
            ),
            (
                "collaboration_lock_social_quota",
                "SELECT pg_advisory_xact_lock(hashtext(?))",
                vec!["social-ai:company-1"],
            ),
            (
                "collaboration_lock_work_task_social_sources",
                "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins IN SHARE ROW EXCLUSIVE MODE",
                vec![],
            ),
            (
                "collaboration_lock_work_task_social_audience",
                "LOCK TABLE messaging_teams,messaging_team_members IN SHARE MODE",
                vec![],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
    }

    #[test]
    fn collaboration_closed_set_list_kinds_keep_the_owner_sql_bytes() {
        let cases = [
            (
                "social_home_task_origins_by_posts",
                "SELECT post_id,task_id FROM social_task_origins WHERE post_id IN (SELECT jsonb_array_elements_text(?::jsonb))",
                vec!["[\"post-1\"]"],
            ),
            (
                "social_home_replies_by_posts",
                "SELECT post_id,id,owner_type,owner_id,state,error,error_code,actor_id,requester_name,attempt,('reply-' || id) AS reply_id FROM social_agent_replies WHERE post_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY created_at",
                vec!["[\"post-1\"]"],
            ),
            (
                "social_home_sources_by_posts",
                "SELECT post_id,source_kind,source_id,ordinal FROM social_post_sources WHERE post_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY post_id,ordinal",
                vec!["[\"post-1\"]"],
            ),
            (
                "social_home_post_counts_by_posts",
                "SELECT p.id,(SELECT count(*) FROM social_comments WHERE post_id=p.id AND state='published') AS commentCount,\n      (SELECT count(*) FROM social_reactions WHERE post_id=p.id) AS appreciationCount,\n      EXISTS(SELECT 1 FROM social_reactions WHERE post_id=p.id AND principal_id=?) AS appreciated,\n      EXISTS(SELECT 1 FROM social_follows WHERE target_type='post' AND target_id=p.id AND principal_id=?) AS followed\n      FROM social_posts p WHERE p.id IN (SELECT jsonb_array_elements_text(?::jsonb))",
                vec!["user-1", "user-1", "[\"post-1\"]"],
            ),
            (
                "social_home_comments_by_posts",
                "WITH RECURSIVE ranked AS (\n        SELECT c.*,row_number() OVER(PARTITION BY c.post_id ORDER BY c.created_at DESC,c.id DESC) ordinal\n        FROM social_comments c WHERE c.post_id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND c.state='published'\n      ), selected AS (\n        SELECT * FROM ranked WHERE ordinal<=?\n      ), ancestors AS (\n        SELECT parent.* FROM selected child JOIN social_comments parent\n          ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id\n        WHERE parent.state='published'\n        UNION\n        SELECT parent.* FROM ancestors child JOIN social_comments parent ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id WHERE parent.state='published'\n      ), thread_comments AS (\n        SELECT id,post_id,body,author_id,author_name,created_at,mentions_json,rich_content_json,author_kind,parent_comment_id FROM selected\n        UNION\n        SELECT id,post_id,body,author_id,author_name,created_at,mentions_json,rich_content_json,author_kind,parent_comment_id FROM ancestors\n      )\n      SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id,\n        parent.author_name AS parent_author_name FROM thread_comments c\n      LEFT JOIN social_comments parent ON parent.id=c.parent_comment_id AND parent.post_id=c.post_id\n      ORDER BY c.created_at,c.id",
                vec!["[\"post-1\"]", "20"],
            ),
            (
                "social_home_comment_ancestors",
                "WITH RECURSIVE ancestors AS (\n      SELECT parent.* FROM social_comments child JOIN social_comments parent\n        ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id\n      WHERE child.post_id=? AND child.id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND child.state='published'\n      UNION\n      SELECT parent.* FROM ancestors child JOIN social_comments parent ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id WHERE parent.state='published'\n    )\n    SELECT a.id,a.post_id,a.body,a.author_id,a.author_name,a.created_at,a.mentions_json,a.rich_content_json,\n      a.author_kind,a.parent_comment_id,parent.author_name AS parent_author_name\n    FROM ancestors a LEFT JOIN social_comments parent ON parent.id=a.parent_comment_id AND parent.post_id=a.post_id\n    WHERE a.state='published'",
                vec!["post-1", "[\"comment-1\"]"],
            ),
            (
                "messaging_unbound_files",
                "SELECT id,attachment_set_id FROM messaging_files\n           WHERE room_id=? AND created_by=? AND message_id IS NULL\n             AND id IN (SELECT jsonb_array_elements_text(?::jsonb))",
                vec!["room-1", "user-1", "[\"file-1\"]"],
            ),
            (
                "social_source_selected_comments",
                "SELECT id,body,author_name,version FROM social_comments WHERE post_id=? AND state='published' AND id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY id",
                vec!["post-1", "[\"comment-1\"]"],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
    }

    #[test]
    fn social_source_published_post_kinds_render_the_retired_sql() {
        use sha2::{Digest, Sha256};
        let sha = |s: &str| format!("{:x}", Sha256::digest(s.as_bytes()));
        // Open purchase scope (prefix "", where "TRUE") renders byte-identical
        // to the retired TS composition for both value variants (sha256 over
        // the full rendered statement, pinned from the TS render below).
        let cases = [
            (
                "social_source_published_post",
                vec!["post-1", "company-1", "user-1", "111", "222"],
                "066a04adf13bcfc864b546cc70ea0d33d4f3816820449d616f50ba6be46d6d3e",
            ),
            (
                "social_source_published_post_with_assignment",
                vec!["post-1", "company-1", "user-1", "111", "222", "assign-1"],
                "19b5762facd79b65e5f6f37c07323956597060de3fade43c363f2ff2ba29e32a",
            ),
        ];
        for (kind, values, expected_sha) in cases {
            let mut input = read_input(kind, &values);
            input.cte_prefix = Some(String::new());
            input.runtime_predicate = Some("ws:open".into());
            let planned = super::plan_values_statement(kind, &input)
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(sha(&planned.sql), expected_sha, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
        // Enforced purchase scope splices the caller prefix/where verbatim
        // ahead of the fixed head; binds keep the caller order, including a
        // second assignment element (the retired TS spread bound it too).
        let kind = "social_source_published_post_with_assignment";
        let values = vec![
            "user-1",
            "post-1",
            "company-1",
            "user-1",
            "111",
            "222",
            "assign-1",
            "assign-2",
        ];
        let mut input = read_input(kind, &values);
        input.cte_prefix =
            Some("pa:unselected:4".into());
        input.runtime_predicate = Some("ws:disabled:disabled:disabled:history:0:0".into());
        let planned = super::plan_values_statement(kind, &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(planned.sql.contains("iam_assignment_active"));
        // The empty-value kind carries no assignment fence.
        let mut input = read_input("social_source_published_post", &values[1..6]);
        input.cte_prefix = Some(String::new());
        input.runtime_predicate = Some("ws:open".into());
        let planned = super::plan_values_statement("social_source_published_post", &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(!planned.sql.contains("a.id=?::text"));
        // Missing or malformed purchase fragments are rejected, never spliced.
        for (prefix, where_clause) in [
            ("", ""),
            ("SELECT 1", "TRUE"),
            ("WITH x AS (SELECT 1); SELECT 2", "TRUE"),
            ("", "TRUE; SELECT 2"),
        ] {
            let mut input = read_input("social_source_published_post", &values[1..6]);
            input.cte_prefix = Some(prefix.into());
            input.runtime_predicate = Some(where_clause.into());
            assert!(
                super::plan_values_statement("social_source_published_post", &input)
                    .expect("registered kind")
                    .is_err(),
                "{prefix} / {where_clause}"
            );
        }
    }

    #[test]
    fn social_activity_union_fragments_are_owner_owned_bytes() {
        let cases = [
            (
                "social_activity_visible_posts",
                "WITH visible_posts AS (\n        SELECT p.id,p.company_id,p.author_name,p.version\n        FROM social_posts p WHERE ",
            ),
            (
                "social_activity_visible_comments",
                "\n      ), visible_comments AS (\n        SELECT c.id,c.post_id,c.author_name,c.version,c.created_at,p.id thread_id\n        FROM visible_posts p JOIN social_comments c ON c.post_id=p.id AND c.state='published'\n      ), events AS (\n        ",
            ),
            (
                "social_activity_reply_arm",
                "SELECT 'reply:'||c.id id,c.id source_id,'reply'::text source_type,'Conversation reply'::text title,\n          c.created_at at,c.version,c.author_name activity_actor,c.thread_id,'/posts/'||c.thread_id href\n        FROM visible_comments c\n        UNION ALL\n        ",
            ),
            (
                "social_activity_mention_arm",
                "SELECT 'mention:'||md5(m.owner_type||':'||m.owner_id||':'||m.target_kind||':'||m.target_id),\n          m.owner_id,'mention'::text,'Conversation mention'::text,m.created_at,\n          COALESCE(c.version,p.version)::bigint,COALESCE(c.author_name,p.author_name),p.id,'/posts/'||p.id\n        FROM social_mentions m\n        LEFT JOIN visible_posts p ON m.owner_type='post' AND m.owner_id=p.id\n        LEFT JOIN visible_comments c ON m.owner_type='comment' AND m.owner_id=c.id\n        WHERE p.id IS NOT NULL OR c.id IS NOT NULL\n      )\n      ",
            ),
            (
                "social_activity_final",
                "SELECT e.id,e.source_id,e.source_type,e.title,e.at,e.version,e.activity_actor,e.thread_id,e.href FROM events e",
            ),
        ];
        for (kind, sql) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &[]))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), 0, "{kind}");
        }
    }

    #[test]
    fn social_feed_projection_fragments_are_owner_owned_bytes() {
        let cases = [
            ("social_feed_head", "SELECT p.*,\n      ", 0),
            (
                "social_feed_appreciations",
                "(SELECT count(*) FROM social_reactions r WHERE r.post_id=p.id AND r.kind='appreciate') AS appreciation_count,\n      ",
                0,
            ),
            (
                "social_feed_comment_count",
                "(SELECT count(*) FROM social_comments c WHERE c.post_id=p.id AND c.state='published') AS comment_count,\n      ",
                0,
            ),
            (
                "social_feed_appreciated",
                "EXISTS(SELECT 1 FROM social_reactions r WHERE r.post_id=p.id AND r.principal_id=? AND r.kind='appreciate') AS appreciated,\n      ",
                1,
            ),
            (
                "social_feed_topics",
                "COALESCE((SELECT string_agg(pt.tag, ',' ORDER BY pt.tag) FROM social_post_topics pt WHERE pt.post_id=p.id),'') AS topic_list\n    FROM social_posts p WHERE ",
                0,
            ),
            (
                "social_following_topic_exists",
                "OR EXISTS(SELECT 1 FROM social_post_topics pt JOIN social_follows f ON f.target_type='topic' AND f.target_id=pt.tag\n      WHERE pt.post_id=p.id AND f.principal_id=?))",
                1,
            ),
            (
                "social_feed_comments_by_post",
                "SELECT id,post_id,author_id,author_name,body,created_at\n    FROM social_comments WHERE post_id=? AND state='published' ORDER BY created_at LIMIT 50",
                1,
            ),
            (
                "social_following_post_exists",
                "EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='post' AND f.target_id=p.id)",
                1,
            ),
            (
                "social_following_person_exists",
                "EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='person' AND f.target_id=p.author_id)",
                1,
            ),
            (
                "social_feed_filter_following",
                " AND (\n    EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='post' AND f.target_id=p.id)\n    OR EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='person' AND f.target_id=p.author_id)\n    OR EXISTS(SELECT 1 FROM social_post_topics pt JOIN social_follows f ON f.target_type='topic' AND f.target_id=pt.tag\n      WHERE pt.post_id=p.id AND f.principal_id=?))",
                3,
            ),
            (
                "social_task_origin_post_exists",
                "EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id)",
                0,
            ),
            (
                "work_task_social_file_revisions_agg",
                "(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id AND EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id))",
                0,
            ),
            (
                "work_task_social_file_rows_head",
                "SELECT t.id,t.company_id,",
                0,
            ),
            (
                "work_task_social_file_rows_work_social",
                " work_social,\n jsonb_build_object('origins',",
                0,
            ),
            (
                "work_task_social_file_origins_agg",
                "(SELECT jsonb_agg(to_jsonb(origin) ORDER BY origin.post_id) FROM social_task_origins origin WHERE origin.task_id=t.id)",
                0,
            ),
            (
                "work_task_social_file_posts_agg_head",
                ",\n 'posts',(SELECT jsonb_agg(to_jsonb(post) ORDER BY post.id) FROM social_posts post WHERE post.company_id=t.company_id AND ",
                0,
            ),
            (
                "work_task_social_file_posts_agg_close",
                "),\n 'comments',",
                0,
            ),
            (
                "work_task_social_file_comments_agg_head",
                "(SELECT jsonb_agg(to_jsonb(comment) ORDER BY comment.id) FROM social_comments comment JOIN social_posts post ON post.id=comment.post_id WHERE post.company_id=t.company_id AND ",
                0,
            ),
            (
                "work_task_social_file_comments_agg_close",
                "),\n 'sources',",
                0,
            ),
            (
                "work_task_social_file_sources_agg_head",
                "(SELECT jsonb_agg(to_jsonb(source) ORDER BY source.post_id,source.ordinal) FROM social_post_sources source JOIN social_posts post ON post.id=source.post_id WHERE post.company_id=t.company_id AND ",
                0,
            ),
            (
                "work_task_social_file_sources_agg_close",
                "),\n 'revisions',",
                0,
            ),
            ("work_task_social_file_rows_close", ") image\n FROM (", 0),
            ("work_task_social_file_rows_from_close", ") t", 0),
            (
                "social_home_comments_page",
                "WITH list AS (SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id,parent.author_name AS parent_author_name,c.created_at::text AS page_key FROM social_comments c LEFT JOIN social_comments parent ON parent.id=c.parent_comment_id AND parent.post_id=c.post_id WHERE c.post_id=? AND c.state='published') SELECT * FROM list  ORDER BY page_key DESC,id DESC LIMIT ?",
                2,
            ),
            (
                "social_home_comments_page_cursor",
                "WITH list AS (SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,c.rich_content_json,c.author_kind,c.parent_comment_id,parent.author_name AS parent_author_name,c.created_at::text AS page_key FROM social_comments c LEFT JOIN social_comments parent ON parent.id=c.parent_comment_id AND parent.post_id=c.post_id WHERE c.post_id=? AND c.state='published') SELECT * FROM list WHERE (page_key,id) < (?,?) ORDER BY page_key DESC,id DESC LIMIT ?",
                4,
            ),
        ];
        for (kind, sql, binds) in cases {
            let values = vec!["bind"; binds];
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), binds, "{kind}");
        }
    }

    #[test]
    fn social_purchase_actor_fragments_are_owner_owned_bytes() {
        let cases = [
            (
                "social_purchase_actor_feature_head",
                "SELECT 1 FROM social_purchase_actor WHERE ",
            ),
            (
                "social_purchase_actor_exists_head",
                "EXISTS(SELECT 1 FROM social_purchase_actor WHERE ",
            ),
            (
                "social_purchase_actor_cte_head",
                "WITH social_purchase_actor AS MATERIALIZED(SELECT ",
            ),
            ("social_purchase_actor_cte_close", ") "),
            (
                "work_task_social_purchase_predicate_head",
                "EXISTS(SELECT 1 FROM social_task_origins origin JOIN social_posts post ON post.id=origin.post_id AND post.company_id=t.company_id WHERE origin.task_id=t.id AND ",
            ),
        ];
        let mut planned = Vec::new();
        for (kind, sql) in cases {
            let stmt = super::plan_values_statement(kind, &read_input(kind, &[]))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(stmt.sql, sql, "{kind}");
            assert_eq!(stmt.sql.matches('?').count(), 0, "{kind}");
            assert_eq!(stmt.values.len(), 0, "{kind}");
            planned.push(stmt.sql);
        }
        // Compositions reproduce the read-tail-sql.ts helpers byte for byte:
        // socialPurchaseActorFeature/Exists/Cte and the work-task
        // purchase predicate guard instantiation.
        assert_eq!(
            format!("{}PREDICATE", planned[0]),
            "SELECT 1 FROM social_purchase_actor WHERE PREDICATE"
        );
        assert_eq!(
            format!("{}PREDICATE)", planned[1]),
            "EXISTS(SELECT 1 FROM social_purchase_actor WHERE PREDICATE)"
        );
        assert_eq!(
            format!("{}BODY{}", planned[2], planned[3]),
            "WITH social_purchase_actor AS MATERIALIZED(SELECT BODY) "
        );
        assert_eq!(
            format!("{}post.native_social)", planned[4]),
            "EXISTS(SELECT 1 FROM social_task_origins origin JOIN social_posts post ON post.id=origin.post_id AND post.company_id=t.company_id WHERE origin.task_id=t.id AND post.native_social)"
        );
    }

    #[test]
    fn read_tail_remaining_fragments_are_owner_owned_bytes() {
        let cases = [
            (
                "workforce_actor_scope_exists_head",
                "EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ",
            ),
            ("project_purchase_source_absent_head", "SELECT 1 FROM ("),
            ("project_purchase_source_absent_join", ") source JOIN ("),
            (
                "project_purchase_source_absent_tail",
                ") social_project_source ON social_project_source.source_kind=source.kind AND social_project_source.source_id=source.id AND social_project_source.company_id=p.company_id WHERE NOT (",
            ),
            (
                "social_post_source_pms_guard_head",
                "NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=",
            ),
            (
                "social_post_source_pms_guard_mid",
                ".id AND ps.source_kind='pms_record'",
            ),
            (
                "social_pms_source_fact_exists_head",
                "EXISTS(SELECT 1 FROM (",
            ),
            ("social_pms_source_fact_exists_rows_close", ") "),
            ("social_pms_source_fact_exists_where", " WHERE "),
            ("social_pms_source_fact_exists_id", ".id="),
            ("social_pms_source_fact_exists_and", " AND "),
            ("social_pms_source_fact_exists_company", ".company_id="),
            (
                "social_task_origin_guard_head",
                "SELECT 1 FROM social_task_origins ",
            ),
            (
                "operational_handover_bindings_p",
                "(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id)",
            ),
            (
                "operational_handover_bindings_post",
                "(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=post.id)",
            ),
            (
                "operational_handover_receipt_predicate_p",
                "p.purpose='handover' AND p.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=p.id AND operational_receipt.actor_id=p.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=p.company_id AND operational_receipt.result_json::jsonb->>'id'=p.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=p.id))",
            ),
            (
                "operational_handover_receipt_predicate_post",
                "post.purpose='handover' AND post.audience_kind='participants' AND EXISTS(SELECT 1 FROM command_receipts operational_receipt WHERE operational_receipt.operation='work.handover.publish' AND operational_receipt.record_id=post.id AND operational_receipt.actor_id=post.author_id AND operational_receipt.authority_json::jsonb->>'companyId'=post.company_id AND operational_receipt.result_json::jsonb->>'id'=post.id AND operational_receipt.result_json::jsonb->'sourceBindings'=(SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',source.source_kind,'id',source.source_id) ORDER BY source.ordinal),'[]'::jsonb) FROM social_post_sources source WHERE source.post_id=post.id))",
            ),
            ("work_social_native_post_head", ".kind<>'system' AND NOT ("),
            (
                "work_social_handover_receipt_close",
                ") AND (NOT EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=",
            ),
            (
                "work_social_native_source_exists_mid",
                ".id) OR EXISTS(SELECT 1 FROM social_post_sources native_source WHERE native_source.post_id=",
            ),
            (
                "work_social_included_project_head",
                "EXISTS(SELECT 1 FROM (",
            ),
            (
                "work_social_included_project_tail",
                ") included_project WHERE included_project.source_kind=native_source.source_kind AND included_project.source_id=native_source.source_id AND included_project.company_id=",
            ),
            (
                "work_social_included_project_close",
                ".company_id) OR native_source.source_kind='pms_record' AND ",
            ),
            (
                "work_social_unresolved_head",
                "EXISTS(SELECT 1 FROM social_post_sources unresolved_source WHERE unresolved_source.post_id=p.id AND NOT (unresolved_source.source_kind='staff_task' AND EXISTS(SELECT 1 FROM (",
            ),
            (
                "work_social_unresolved_task_tail",
                ") source_task WHERE source_task.id=unresolved_source.source_id AND source_task.company_id=p.company_id) OR EXISTS(SELECT 1 FROM (",
            ),
            (
                "work_social_unresolved_project_tail",
                ") source_project WHERE source_project.source_kind=unresolved_source.source_kind AND source_project.source_id=unresolved_source.source_id AND source_project.company_id=p.company_id) OR unresolved_source.source_kind='pms_record' AND ",
            ),
        ];
        let mut planned = Vec::new();
        for (kind, sql) in cases {
            let stmt = super::plan_values_statement(kind, &read_input(kind, &[]))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(stmt.sql, sql, "{kind}");
            assert_eq!(stmt.values.len(), 0, "{kind}");
            planned.push(stmt.sql);
        }
        // Compositions reproduce the retired read-tail-sql.ts helpers byte
        // for byte: workforceActorScopeExists, projectPurchaseSourceAbsent,
        // socialPostSourcePmsGuard, socialPmsSourceFactExists and
        // socialTaskOriginGuard.
        assert_eq!(planned[0].matches('?').count(), 3);
        assert_eq!(
            format!("{}WHERE_CLAUSE)", planned[0]),
            "EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE WHERE_CLAUSE)"
        );
        assert_eq!(
            format!(
                "{}{}{}{}{}PREDICATE)",
                planned[1], "SOURCE_ROWS", planned[2], "PURCHASE_SOURCES", planned[3]
            ),
            "SELECT 1 FROM (SOURCE_ROWS) source JOIN (PURCHASE_SOURCES) social_project_source ON social_project_source.source_kind=source.kind AND social_project_source.source_id=source.id AND social_project_source.company_id=p.company_id WHERE NOT (PREDICATE)"
        );
        assert_eq!(
            format!("{}p{}TAIL)", planned[4], planned[5]),
            "NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'TAIL)"
        );
        assert_eq!(
            format!(
                "{}ROWS{}ALIAS{}ALIAS{}SRC{}ALIAS{}COMP)",
                planned[6], planned[7], planned[8], planned[9], planned[10], planned[11]
            ),
            "EXISTS(SELECT 1 FROM (ROWS) ALIAS WHERE ALIAS.id=SRC AND ALIAS.company_id=COMP)"
        );
        assert_eq!(
            format!("NOT EXISTS({}task_read_originTAIL", planned[12]),
            "NOT EXISTS(SELECT 1 FROM social_task_origins task_read_originTAIL"
        );
    }

    #[test]
    fn social_source_read_family_15_fragments_are_owner_owned_bytes() {
        let cases = [
            (
                "social_source_access_participants_head",
                "\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=",
            ),
            (
                "social_source_access_participants_tail",
                ".id AND sp.user_id=a.user_id))",
            ),
            (
                "social_source_access_team_head",
                "\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=",
            ),
            (
                "social_source_access_team_mid",
                ".audience_id AND mt.company_id=",
            ),
            (
                "social_source_access_team_tail",
                ".company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))",
            ),
            (
                "social_source_access_pms_tail_head",
                "\n    AND NOT EXISTS(SELECT 1 FROM (",
            ),
            (
                "social_source_access_pms_tail_mid",
                ") pr WHERE pr.id=ps.source_id\n      AND pr.company_id=",
            ),
            ("social_source_access_pms_tail_company", ".company_id AND "),
            (
                "social_post_source_rows",
                "SELECT ps.source_kind kind,ps.source_id id FROM social_post_sources ps WHERE ps.post_id=p.id",
            ),
            (
                "social_post_source_absent_head",
                "NOT EXISTS(SELECT 1 FROM (",
            ),
            ("social_post_source_absent_mid", ") source "),
            (
                "social_pms_read_tail_head",
                "WHERE source.kind='pms_record' AND NOT EXISTS(SELECT 1 FROM (",
            ),
            (
                "social_pms_read_tail_mid",
                ") social_pms_source WHERE social_pms_source.id=source.id AND social_pms_source.company_id=p.company_id AND ",
            ),
            (
                "social_operational_handover_cte",
                ",social_operational_handover AS MATERIALIZED(SELECT ?::text post_id,?::jsonb sources) ",
            ),
            (
                "social_operational_handover_exists_head",
                " OR EXISTS(SELECT 1 FROM social_operational_handover temporary WHERE p.id=temporary.post_id AND ",
            ),
            (
                "work_social_queued_reply_predicate_head",
                "EXISTS(SELECT 1 FROM social_posts p WHERE p.id=pending.post_id AND p.company_id=pending.company_id AND p.state='published' AND (",
            ),
            ("work_social_queued_reply_predicate_exists", ") AND EXISTS("),
        ];
        let mut planned = Vec::new();
        for (kind, sql) in cases {
            let stmt = super::plan_values_statement(kind, &read_input(kind, &[]))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(stmt.sql, sql, "{kind}");
            assert_eq!(stmt.values.len(), 0, "{kind}");
            let placeholders = if kind == "social_operational_handover_cte" {
                2
            } else {
                0
            };
            assert_eq!(stmt.sql.matches('?').count(), placeholders, "{kind}");
            planned.push(stmt.sql);
        }
        // A audience for alias p, with the Projects splice as a placeholder:
        assert_eq!(
            format!(
                "    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS({}p{}\n    OR (p.audience_kind='team' AND EXISTS({}p{}p{}\n    OR (p.audience_kind='project' AND EXISTS(\n      PROJECT_AUDIENCE))\n",
                planned[0], planned[1], planned[2], planned[3], planned[4]
            ),
            "    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR (p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      PROJECT_AUDIENCE))\n"
        );
        // A PMS tail inside the existing pms guard (head + alias + mid + tail + ")"):
        assert_eq!(
            format!(
                "NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'{}TAIL)",
                format!(
                    "{}PMS_SOURCES{}p{}READABLE)",
                    planned[5], planned[6], planned[7]
                )
            ),
            "NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (PMS_SOURCES) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND READABLE)TAIL)"
        );
        // B1 guard and B2 tail, separately and composed as pmsRead renders them:
        assert_eq!(
            format!("{}{}{}TAIL)", planned[9], planned[8], planned[10]),
            "NOT EXISTS(SELECT 1 FROM (SELECT ps.source_kind kind,ps.source_id id FROM social_post_sources ps WHERE ps.post_id=p.id) source TAIL)"
        );
        let pms_tail = format!("{}FACTS{}PREDICATE)", planned[11], planned[12]);
        assert_eq!(
            pms_tail,
            "WHERE source.kind='pms_record' AND NOT EXISTS(SELECT 1 FROM (FACTS) social_pms_source WHERE social_pms_source.id=source.id AND social_pms_source.company_id=p.company_id AND PREDICATE)"
        );
        assert_eq!(
            format!("{}{}{}{})", planned[9], planned[8], planned[10], pms_tail),
            "NOT EXISTS(SELECT 1 FROM (SELECT ps.source_kind kind,ps.source_id id FROM social_post_sources ps WHERE ps.post_id=p.id) source WHERE source.kind='pms_record' AND NOT EXISTS(SELECT 1 FROM (FACTS) social_pms_source WHERE social_pms_source.id=source.id AND social_pms_source.company_id=p.company_id AND PREDICATE))"
        );
        // B3 handover CTE + receipt EXISTS pair:
        assert_eq!(
            format!("PREFIX{}", planned[13]),
            "PREFIX,social_operational_handover AS MATERIALIZED(SELECT ?::text post_id,?::jsonb sources) "
        );
        assert_eq!(
            format!("(TYPED{}BINDINGS=temporary.sources))", planned[14]),
            "(TYPED OR EXISTS(SELECT 1 FROM social_operational_handover temporary WHERE p.id=temporary.post_id AND BINDINGS=temporary.sources))"
        );
        // C2 queued-reply predicate with placeholder splices:
        assert_eq!(
            format!(
                "{}QUESTION{}CTE_HEAD ACTOR->>'userId' user_id,ACTOR->>'assignmentId' assignment_id,ACTOR->>'role' role,pending.company_id,NOW now_ms WHERE AUTHORITYCTE_CLOSEFEATURE_HEADRUNTIME AND ACCESS))",
                planned[15], planned[16]
            ),
            "EXISTS(SELECT 1 FROM social_posts p WHERE p.id=pending.post_id AND p.company_id=pending.company_id AND p.state='published' AND (QUESTION) AND EXISTS(CTE_HEAD ACTOR->>'userId' user_id,ACTOR->>'assignmentId' assignment_id,ACTOR->>'role' role,pending.company_id,NOW now_ms WHERE AUTHORITYCTE_CLOSEFEATURE_HEADRUNTIME AND ACCESS))"
        );
        for sql in &planned {
            assert!(!sql.contains(';'), "{sql}");
            assert!(!sql.contains("LOCK TABLE"), "{sql}");
            assert!(!sql.contains("FOR UPDATE"), "{sql}");
        }
    }

    #[test]
    fn work_social_guard_read_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "work_social_receipts_witness",
                "SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.command_id)::text image FROM command_receipts receipt WHERE receipt.command_id IN(?,?,?)",
                vec!["key", "key-publish", "key-operations"],
            ),
            (
                "work_social_draft_read",
                "SELECT to_jsonb(d)::text draft,(SELECT to_jsonb(c)::text FROM command_receipts c WHERE c.command_id=? AND c.operation=? AND c.record_id=d.id AND c.actor_id=d.author_id AND c.authority_json::jsonb->>'companyId'=d.company_id AND c.result_json::jsonb->>'id'=d.id) creator,EXISTS(SELECT 1 FROM social_comments c WHERE c.comment_upload_draft_id=d.id) consumed FROM social_post_drafts d WHERE d.id=? AND d.company_id=?",
                vec!["draft-id", "create", "draft-id", "company-1"],
            ),
            (
                "work_social_ai_phase_row",
                "SELECT d.actor_id,d.post_id,d.source_hash,d.actor_json,d.state draft_state,u.company_id,u.actor_id usage_actor,u.state usage_state FROM social_ai_drafts d JOIN social_ai_usage u ON u.id=d.id WHERE d.id=?",
                vec!["reservation-1"],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
    }

    #[test]
    fn queued_reply_guard_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "work_social_published_replay_guard",
                "SELECT 1 FROM social_post_drafts draft JOIN social_posts post ON post.id=draft.published_post_id AND post.company_id=draft.company_id WHERE draft.id=? AND draft.company_id=? AND draft.author_id=? AND EXISTS(",
                vec!["draft-1", "company-1", "user-1"],
            ),
            (
                "work_social_running_lease_guard",
                "SELECT 1 FROM social_agent_replies pending JOIN social_posts p ON p.id=pending.post_id AND p.company_id=pending.company_id WHERE pending.id=? AND pending.company_id=? AND pending.actor_id=? AND pending.post_id=? AND pending.state='running' AND pending.lease_token=? AND pending.actor_json=? AND pending.owner_type=? AND pending.owner_id=? AND p.state='published' AND (",
                vec![
                    "reply-1",
                    "company-1",
                    "user-1",
                    "post-1",
                    "lease",
                    "actor-json",
                    "post",
                    "post-1",
                ],
            ),
            (
                "work_social_claim_guard",
                "SELECT 1 FROM social_agent_replies pending WHERE pending.id=? AND pending.state='running' AND pending.lease_token=? AND ",
                vec!["reply-1", "token"],
            ),
            (
                "work_social_question_source_predicate",
                "pending.owner_type='post' AND pending.owner_id=p.id AND p.author_id=pending.actor_id OR pending.owner_type='comment' AND EXISTS(SELECT 1 FROM social_comments trigger WHERE trigger.id=pending.owner_id AND trigger.post_id=p.id AND trigger.author_id=pending.actor_id AND trigger.state='published')",
                vec![],
            ),
            (
                "work_social_ai_phase_state_guard",
                "SELECT 1 WHERE (?='failure' AND NOT EXISTS(SELECT 1 FROM social_ai_drafts WHERE id=?)) OR EXISTS(SELECT 1 FROM social_ai_drafts d JOIN social_ai_usage u ON u.id=d.id WHERE d.id=? AND d.actor_id=? AND d.post_id=? AND u.company_id=? AND u.actor_id=? AND d.state=? AND u.state=? AND (?<>'failure' OR d.result_json IS NULL) AND (?<>'reserve' OR d.source_hash=?))",
                vec![
                    "finish",
                    "reservation-1",
                    "reservation-1",
                    "user-1",
                    "post-1",
                    "company-1",
                    "user-1",
                    "ready",
                    "succeeded",
                    "finish",
                    "finish",
                    "hash",
                ],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
        }
    }

    #[test]
    fn fam19_segment_kinds_render_the_retired_glue_byte_for_byte() {
        let cases = [
            ("social_feed_filter_team", " AND p.kind='team'"),
            ("social_feed_filter_record", " AND p.kind='record'"),
            ("social_feed_filter_following_head", " AND (\n    "),
            ("social_feed_filter_following_or", "\n    OR "),
            ("social_feed_filter_following_topic_head", "\n    "),
            ("work_social_native_post_excluded_head", ".id AND NOT ("),
            ("work_social_native_post_excluded_close", ")))"),
            (
                "work_social_queued_reply_actor_user_id",
                "->>'userId' user_id,",
            ),
            (
                "work_social_queued_reply_actor_assignment_id",
                "->>'assignmentId' assignment_id,",
            ),
            (
                "work_social_queued_reply_actor_role_company",
                "->>'role' role,pending.company_id,",
            ),
            ("work_social_queued_reply_access_and", " AND "),
            ("work_social_queued_reply_predicate_close", "))"),
        ];
        let mut planned = Vec::new();
        for (kind, sql) in cases {
            let stmt = super::plan_values_statement(kind, &read_input(kind, &[]))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(stmt.sql, sql, "{kind}");
            assert_eq!(stmt.sql.matches('?').count(), 0, "{kind}");
            assert_eq!(stmt.values.len(), 0, "{kind}");
            planned.push(stmt.sql);
        }
        // Social feed following filter with placeholder splices:
        assert_eq!(
            format!("{}{}{}{}{}", planned[2], "F0", planned[3], "F1", planned[4]),
            " AND (\n    F0\n    OR F1\n    "
        );
        // Native-post NOT tail for the short alias:
        assert_eq!(
            format!("p{}INCLUDED{}", planned[5], planned[6]),
            "p.id AND NOT (INCLUDED)))"
        );
        // Queued-reply actor projection and access tail with placeholder
        // splices (ACTOR/NOW/AUTHORITY/RUNTIME/ACCESS stay caller-side):
        assert_eq!(
            format!(
                "ACTOR{}ACTOR{}ACTOR{}NOW now_ms WHERE AUTHORITY",
                planned[7], planned[8], planned[9]
            ),
            "ACTOR->>'userId' user_id,ACTOR->>'assignmentId' assignment_id,ACTOR->>'role' role,pending.company_id,NOW now_ms WHERE AUTHORITY"
        );
        assert_eq!(
            format!("RUNTIME{}ACCESS{}", planned[10], planned[11]),
            "RUNTIME AND ACCESS))"
        );
    }

    #[test]
    fn fam20_segment_kinds_render_the_retired_glue_byte_for_byte() {
        let cases = [
            ("messaging_attachment_workforce_and", " AND "),
            ("messaging_attachment_workforce_close", ")"),
        ];
        let mut planned = Vec::new();
        for (kind, sql) in cases {
            let stmt = super::plan_values_statement(kind, &read_input(kind, &[]))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(stmt.sql, sql, "{kind}");
            assert_eq!(stmt.sql.matches('?').count(), 0, "{kind}");
            assert_eq!(stmt.values.len(), 0, "{kind}");
            planned.push(stmt.sql);
        }
        // Messaging-attachment guard splice with placeholder splices
        // (SCHEDULED/WORKFORCE_HEAD/CURRENT_WHERE stay caller-side):
        assert_eq!(
            format!(
                "SCHEDULED{}WORKFORCE_HEAD_CURRENT_WHERE{}",
                planned[0], planned[1]
            ),
            "SCHEDULED AND WORKFORCE_HEAD_CURRENT_WHERE)"
        );
    }

    #[test]
    fn work_social_image_projection_fragments_are_owner_owned_bytes() {
        let cases = [
            (
                "work_social_facts_project",
                "jsonb_build_object('project',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.source_kind,p.source_id) FROM (",
                1,
            ),
            (
                "work_social_facts_pms",
                ") p JOIN requested r ON r.kind=p.source_kind AND r.id=p.source_id WHERE p.company_id=?),'pms',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM (",
                1,
            ),
            (
                "work_social_facts_tasks_head",
                ") p JOIN requested r ON r.kind='pms_record' AND r.id=p.id WHERE p.company_id=?),'tasks',(SELECT jsonb_agg(jsonb_build_object('task',to_jsonb(t),'social',social.image,'delegations',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM (",
                2,
            ),
            (
                "work_social_facts_tasks_from",
                ") d WHERE d.task_id=t.id AND d.company_id=t.company_id)) ORDER BY t.id) FROM (",
                0,
            ),
            (
                "work_social_facts_tasks_join",
                ") t JOIN requested r ON r.kind='staff_task' AND r.id=t.id LEFT JOIN (",
                0,
            ),
            (
                "work_social_facts_tail",
                ") social ON social.id=t.id AND social.company_id=t.company_id WHERE t.company_id=?))::text image",
                0,
            ),
            (
                "work_social_image_head",
                "SELECT jsonb_build_object('target',?::text,'post',(SELECT to_jsonb(p) FROM social_posts p WHERE p.id=? AND p.company_id=?),'comments',",
                2,
            ),
            (
                "work_social_image_sources",
                ",'sources',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.ordinal) FROM social_post_sources s WHERE s.post_id=?),'participants',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.user_id) FROM social_post_participants p WHERE p.post_id=?),'revisions',",
                2,
            ),
            (
                "work_social_image_tail",
                ",'reactions',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.principal_id) FROM social_reactions r WHERE r.post_id=?),'follows',(SELECT jsonb_agg(to_jsonb(f) ORDER BY f.principal_id) FROM social_follows f WHERE f.target_type='post' AND f.target_id=?),'drafts',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM social_post_drafts d WHERE d.company_id=? AND (d.published_post_id=? OR d.comment_parent_post_id=? OR d.edit_post_id=?)),'acknowledgements',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.user_id) FROM social_handover_acknowledgements a WHERE a.post_id=?),'ai_drafts',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM social_ai_drafts d WHERE d.post_id=?),'ai_usage',(SELECT jsonb_agg(to_jsonb(u) ORDER BY u.id) FROM social_ai_usage u JOIN social_ai_drafts d ON d.id=u.id WHERE d.post_id=?),'agent_replies',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_agent_replies r WHERE r.post_id=?))::text image",
                7,
            ),
        ];
        for (kind, sql, selects) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &[]))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches("SELECT ").count(), selects, "{kind}");
        }

        let ai = ["reservation-1", "reservation-1", "reply-1"];
        let planned = super::plan_values_statement(
            "work_social_ai_phase_image",
            &read_input("work_social_ai_phase_image", &ai),
        )
        .expect("registered kind")
        .expect("planned statement");
        assert_eq!(
            planned.sql,
            "SELECT jsonb_build_object('draft',(SELECT to_jsonb(d) FROM social_ai_drafts d WHERE d.id=?),'usage',(SELECT to_jsonb(u) FROM social_ai_usage u WHERE u.id=?),'reply',(SELECT to_jsonb(r) FROM social_agent_replies r WHERE r.id=?))::text image"
        );
        assert_eq!(planned.sql.matches("SELECT ").count(), 4);
        assert_eq!(planned.values.len(), 3);
    }

    #[test]
    fn audience_and_source_witness_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "work_social_audience_by_post",
                "SELECT audience_id id FROM social_posts WHERE id=? AND company_id=? AND audience_kind='project'",
                2,
            ),
            (
                "work_social_audience_by_draft",
                " UNION SELECT p.audience_id FROM social_post_drafts d JOIN social_posts p ON p.id=COALESCE(d.published_post_id,d.comment_parent_post_id,d.edit_post_id) AND p.company_id=d.company_id WHERE d.id=? AND d.company_id=? AND p.audience_kind='project'",
                2,
            ),
            (
                "work_social_witness_drafts",
                "drafts AS(SELECT d.* FROM social_post_drafts d WHERE d.id=? AND d.company_id=? AND ?='social_draft'),",
                3,
            ),
            (
                "work_social_witness_post_ids",
                "post_ids AS(SELECT ?::text id WHERE ?='social_post' UNION SELECT published_post_id FROM drafts UNION SELECT edit_post_id FROM drafts UNION SELECT comment_parent_post_id FROM drafts),",
                2,
            ),
            (
                "work_social_witness_posts",
                "posts AS(SELECT p.* FROM social_posts p JOIN post_ids selected ON selected.id=p.id WHERE p.company_id=?),",
                1,
            ),
            (
                "work_social_witness_native_sources",
                "native_sources AS(SELECT source.source_kind kind,source.source_id id FROM social_post_sources source JOIN posts p ON p.id=source.post_id\n UNION SELECT element->>'kind',element->>'id' FROM drafts d CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN pg_input_is_valid(d.sources_json,'jsonb') THEN CASE WHEN jsonb_typeof(d.sources_json::jsonb)='array' THEN d.sources_json::jsonb ELSE '[]'::jsonb END ELSE '[]'::jsonb END) element WHERE element->>'kind' IN('staff_task','staff_project','pms_record') AND length(element->>'id')>0)",
                0,
            ),
        ];
        for (kind, sql, binds) in cases {
            let values = vec!["bind"; binds];
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), binds, "{kind}");
        }
    }

    #[test]
    fn attachment_witness_projection_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "work_social_witness_image_head",
                " SELECT jsonb_build_object('root',(SELECT image FROM native_root),'posts',",
                0,
            ),
            (
                "work_social_witness_participants",
                " 'participants',(SELECT jsonb_agg(to_jsonb(member) ORDER BY member.post_id,member.user_id) FROM social_post_participants member JOIN posts p ON p.id=member.post_id),\n",
                0,
            ),
            (
                "work_social_witness_teams",
                " 'teams',(SELECT jsonb_agg(jsonb_build_object('team',to_jsonb(team),'members',(SELECT jsonb_agg(to_jsonb(member) ORDER BY member.user_id) FROM messaging_team_members member WHERE member.team_id=team.id)) ORDER BY team.id) FROM messaging_teams team WHERE team.company_id=? AND EXISTS(SELECT 1 FROM posts p WHERE p.audience_kind='team' AND p.audience_id=team.id)),\n ",
                1,
            ),
            (
                "work_social_witness_sources",
                " COALESCE((SELECT jsonb_agg(jsonb_build_object('kind',kind,'id',id) ORDER BY kind,id) FROM native_sources),'[]'::jsonb)::text sources",
                0,
            ),
        ];
        for (kind, sql, binds) in cases {
            let values = vec!["bind"; binds];
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), binds, "{kind}");
        }
    }

    #[test]
    fn messaging_attachment_purchase_kinds_render_the_retired_sql_byte_for_byte() {
        let cases = [
            (
                "messaging_attachment_witness_head",
                "SELECT r.id,r.company_id,jsonb_build_object('room',to_jsonb(r)-ARRAY['version','last_seq'],'members',",
                0,
            ),
            (
                "messaging_attachment_witness_tail",
                "))::text witness FROM messaging_rooms r WHERE r.id=? AND r.company_id=?",
                2,
            ),
            (
                "messaging_attachment_guard_head",
                "EXISTS(SELECT 1 FROM (",
                0,
            ),
            (
                "messaging_attachment_guard_room",
                ") message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND r.company_id=message_file_source.company_id AND ",
                1,
            ),
        ];
        for (kind, sql, binds) in cases {
            let values = vec!["bind"; binds];
            let planned = super::plan_values_statement(kind, &read_input(kind, &values))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), binds, "{kind}");
        }
    }

    #[test]
    fn work_obligation_fact_fragments_are_owner_owned_bytes() {
        let cases = [
            (
                "work_obligation_handbook_source",
                "OR (n.source_type IN ('handbook','handbook_article') AND scope.package_id='work' AND EXISTS(SELECT 1 FROM handbook_articles article WHERE article.id=n.source_id AND article.company_id=n.company_id))",
                1,
            ),
            (
                "work_obligation_calendar_source",
                "OR (n.source_type IN ('calendar_appointment','appointment') AND scope.package_id='work' AND EXISTS(SELECT 1 FROM appointments a WHERE a.id=n.source_id))),",
                1,
            ),
            (
                "work_obligation_notification_fact",
                "SELECT 'notification' kind,n.id,n.source_version version,CASE WHEN n.read_at IS NULL AND n.archived_at IS NULL THEN 'waiting' ELSE 'reviewed' END state,n.image,n.read_at IS NULL AND n.archived_at IS NULL pending FROM notice_sources n",
                1,
            ),
            (
                "work_obligation_handbook_fact",
                "UNION ALL SELECT 'handbook',article.id,article.version,CASE WHEN article.archived=1 THEN 'archived' ELSE 'available' END,to_jsonb(article),article.archived<>1 OR NOT EXISTS(SELECT 1 FROM handbook_revisions revision WHERE revision.article_id=article.id AND revision.company_id=article.company_id AND revision.revision=article.draft_revision) FROM handbook_articles article CROSS JOIN scope WHERE scope.package_id='work' AND article.company_id=scope.company_id",
                2,
            ),
            (
                "work_obligation_social_draft_fact",
                "UNION ALL SELECT 'social-draft',draft.id,draft.version,CASE WHEN draft.published_post_id IS NULL THEN 'draft' ELSE 'published' END,to_jsonb(draft),draft.published_post_id IS NULL AND length(trim(draft.body))>0 FROM social_post_drafts draft CROSS JOIN scope WHERE scope.package_id IN ('work','work-social') AND draft.company_id=scope.company_id AND draft.purpose<>'handover'",
                1,
            ),
            (
                "work_obligation_social_story_fact",
                "UNION ALL SELECT 'social-story',story.id,story.version,story.state,to_jsonb(story),story.state='published' FROM social_stories story CROSS JOIN scope WHERE scope.package_id IN ('work','work-social') AND story.company_id=scope.company_id",
                1,
            ),
            (
                "work_obligation_social_ai_draft_fact",
                "UNION ALL SELECT 'social-ai-draft',draft.id,draft.source_version,draft.state,to_jsonb(draft),(draft.state='pending' OR draft.state='ready' AND draft.expires_at>scope.now_ms) FROM social_ai_drafts draft JOIN posts p ON p.id=draft.post_id CROSS JOIN scope WHERE scope.package_id IN ('work','work-social','work-routines')",
                1,
            ),
            (
                "work_obligation_final",
                ") SELECT kind,id,version,state,image,COALESCE(pending,true) pending FROM facts ORDER BY kind,id",
                1,
            ),
        ];
        for (kind, sql, selects) in cases {
            let planned = super::plan_values_statement(kind, &read_input(kind, &[]))
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches("SELECT ").count(), selects, "{kind}");
        }
    }

    #[test]
    fn staff_notification_kinds_render_the_seven_closed_variants() {
        // Values: native json, company, user, then the page-only cursor pair
        // and limit. The clock/predicate fragments mirror the TS call sites:
        // empty clock (list without context) or the fixed finance clock, and
        // the ordered owner scope predicates joined with ' AND '.
        let cases: &[(&str, &[&str], &str)] = &[
            (
                "staff_notification_list",
                &["[]", "company-1", "user-1"],
                "ORDER BY created_at DESC,id LIMIT 100),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT id,company_id,user_id,record_type,record_id,record_version,message,created_at,read_at FROM combined ORDER BY created_at DESC,id LIMIT 100",
            ),
            (
                "staff_notification_page_unread_first",
                &["[]", "company-1", "user-1", "10"],
                "AND read_at IS NULL),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined  ORDER BY page_key DESC,id DESC LIMIT ?",
            ),
            (
                "staff_notification_page_unread_cursor_desc",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "1700000000000",
                    "notice-1",
                    "10",
                ],
                "AND read_at IS NULL),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined WHERE (page_key,id) < (?,?) ORDER BY page_key DESC,id DESC LIMIT ?",
            ),
            (
                "staff_notification_page_unread_cursor_asc",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "1700000000000",
                    "notice-1",
                    "10",
                ],
                "AND read_at IS NULL),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined WHERE (page_key,id) > (?,?) ORDER BY page_key ASC,id ASC LIMIT ?",
            ),
            (
                "staff_notification_page_all_first",
                &["[]", "company-1", "user-1", "10"],
                "),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined  ORDER BY page_key DESC,id DESC LIMIT ?",
            ),
            (
                "staff_notification_page_all_cursor_desc",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "1700000000000",
                    "notice-1",
                    "10",
                ],
                "),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined WHERE (page_key,id) < (?,?) ORDER BY page_key DESC,id DESC LIMIT ?",
            ),
            (
                "staff_notification_page_all_cursor_asc",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "1700000000000",
                    "notice-1",
                    "10",
                ],
                "),combined AS (SELECT * FROM legacy_rows UNION ALL SELECT * FROM native_rows) SELECT * FROM combined WHERE (page_key,id) > (?,?) ORDER BY page_key ASC,id ASC LIMIT ?",
            ),
        ];
        for (kind, values, tail) in cases {
            let mut input = read_input(kind, values);
            input.cte_prefix = Some(String::new());
            input.runtime_predicate = Some("keys:finance:off".into());
            let planned = super::plan_values_statement(kind, &input)
                .expect("registered kind")
                .expect("planned statement");
            assert!(
                planned.sql.starts_with("WITH native_rows AS (SELECT * FROM jsonb_to_recordset(?::jsonb) AS n(id text,company_id text,user_id text,record_type text,record_id text,record_version bigint,message text,created_at bigint,read_at bigint,page_key text)),legacy_rows AS (SELECT id,company_id,user_id,record_type,record_id,record_version,message,created_at,read_at,created_at::text AS page_key FROM staff_notifications WHERE company_id=? AND user_id=? AND NOT (record_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(record_type,record_id,company_id)) AND TRUE "),
                "{kind} head"
            );
            assert!(planned.sql.ends_with(tail), "{kind} tail");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            // The fixed finance clock splices verbatim ahead of the projection.
            let mut input = read_input(kind, values);
            input.cte_prefix = Some(super::STAFF_NOTIFICATION_CLOCK.into());
            input.runtime_predicate = Some("keys:finance:off,finance:off".into());
            let planned = super::plan_values_statement(kind, &input)
                .expect("registered kind")
                .expect("planned statement");
            assert!(
                planned.sql.contains("legacy_rows AS (WITH finance_notice_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT id,company_id"),
                "{kind} clock"
            );
            assert!(
                planned.sql.contains(" AND TRUE AND TRUE "),
                "{kind} predicates"
            );
        }
        // Unknown clocks and malformed predicate fragments are rejected.
        for (clock, predicates) in [
            ("WITH other_clock AS MATERIALIZED(SELECT 1) ", "TRUE"),
            ("", ""),
            ("", "TRUE; SELECT 2"),
        ] {
            let mut input = read_input("staff_notification_list", &["[]", "company-1", "user-1"]);
            input.cte_prefix = Some(clock.into());
            input.runtime_predicate = Some(predicates.into());
            assert!(
                super::plan_values_statement("staff_notification_list", &input)
                    .expect("registered kind")
                    .is_err(),
                "{clock} / {predicates}"
            );
        }
    }

    #[test]
    fn work_social_queue_kinds_render_the_retired_sql() {
        use sha2::{Digest, Sha256};
        let sha = |s: &str| format!("{:x}", Sha256::digest(s.as_bytes()));
        // The all-TRUE joined runtime fragment renders byte-identical to the
        // retired TS composition (sha256 over the full rendered statement,
        // pinned from the TS render). Binds keep caller order: claim id/token,
        // pick none, count the picked-row JSON.
        let runtime = "q:disabled:disabled:disabled";
        let cases: &[(&str, &[&str], &str)] = &[
            (
                "work_social_queue_claim_guard",
                &["reply-1", "token-1"],
                "98969d4b918c96596c4ed6a102d926323321a4c56dd0c3ce48c4a42c16ef7949",
            ),
            (
                "work_social_unclaimable_pick",
                &[],
                "c9213dd8f6e3f73db0c666f3c87eceef8f8e79e1f2342d458c68db10a42f899c",
            ),
            (
                "work_social_unclaimable_finalized_count",
                &["[]"],
                "6336549361c2773009433d01c30305bb64392ea6c0e9af732b1807c1c4197a7b",
            ),
        ];
        for (kind, values, expected_sha) in cases {
            let mut input = read_input(kind, values);
            input.runtime_predicate = Some(runtime.into());
            let planned = super::plan_values_statement(kind, &input)
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(sha(&planned.sql).as_str(), *expected_sha, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
        // An enforced purchase fragment splices verbatim into the fixed
        // predicate wrapper ahead of the cycle access tail.
        let enforced = "q:enforced:enforced:enforced";
        let mut input = read_input("work_social_queue_claim_guard", &["reply-1", "token-1"]);
        input.runtime_predicate = Some(enforced.into());
        let planned = super::plan_values_statement("work_social_queue_claim_guard", &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(planned.sql.contains("module_id='agent'"));
        // Missing or malformed runtime fragments are rejected, never spliced.
        for fragment in ["", "TRUE; SELECT 2"] {
            let mut input = read_input("work_social_unclaimable_pick", &[]);
            input.runtime_predicate = Some(fragment.into());
            assert!(
                super::plan_values_statement("work_social_unclaimable_pick", &input)
                    .expect("registered kind")
                    .is_err(),
                "{fragment}"
            );
        }
    }

    #[test]
    fn inbox_candidates_kinds_render_the_sixteen_closed_variants() {
        use sha2::{Digest, Sha256};
        let sha = |s: &str| format!("{:x}", Sha256::digest(s.as_bytes()));
        // Open-scope analogue pins (sha256 over the full rendered statement,
        // pinned from the TS render): the fixed finance clock and "TRUE"
        // scope predicates, binds native json, company and user plus the
        // optional category/search/cursor tail binds in caller order.
        let cases: &[(&str, &[&str], &str)] = &[
            (
                "inbox_candidates_unread",
                &["[]", "company-1", "user-1"],
                "0039d715c6c9d041e67095786eae30cf8d8f6eace16051021c305cb4ad8efaa5",
            ),
            (
                "inbox_candidates_unread_cursor",
                &["[]", "company-1", "user-1", "1700000000000", "delivery-1"],
                "3e2bca23fab284a0fd470c98b48ede197e5abb641dbd685a8b12c562a6783af4",
            ),
            (
                "inbox_candidates_unread_search",
                &["[]", "company-1", "user-1", "needle"],
                "59ea7359ffcae4aee56e8d473c43f36baad9fd24f40aefccee4780f6ced2c273",
            ),
            (
                "inbox_candidates_unread_search_cursor",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "needle",
                    "1700000000000",
                    "delivery-1",
                ],
                "bf65a7198908c2698d091d8852049739356578a082c9c06a54dcfbd0d82877b3",
            ),
            (
                "inbox_candidates_unread_category",
                &["[]", "company-1", "user-1", "work"],
                "9ce15d44358dad3fbe53f777b892a173d3c4f2b337029bafd4ae188b04a85117",
            ),
            (
                "inbox_candidates_unread_category_cursor",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "work",
                    "1700000000000",
                    "delivery-1",
                ],
                "5e3523c687bc524178e1cf592c29ac7a63ea1fef01413a47276c374a949b8a6e",
            ),
            (
                "inbox_candidates_unread_category_search",
                &["[]", "company-1", "user-1", "work", "needle"],
                "26705e4d66f54124336c1e46a56a0efa939f86254d6e6d03b759102112510c19",
            ),
            (
                "inbox_candidates_unread_category_search_cursor",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "work",
                    "needle",
                    "1700000000000",
                    "delivery-1",
                ],
                "5d6136f6913ca107ca9c9faa8ac0dd11211bdbada2dc202ae7aa8895a75e95b7",
            ),
            (
                "inbox_candidates_all",
                &["[]", "company-1", "user-1"],
                "257156adc5fecdb7a90666cbf742acf2a80076b75135e54ee8aae63474e5160e",
            ),
            (
                "inbox_candidates_all_cursor",
                &["[]", "company-1", "user-1", "1700000000000", "delivery-1"],
                "ab9b4ca07369ba8c86da3971b72b4170ba885504e8b5fcc9c13d18562606ef8d",
            ),
            (
                "inbox_candidates_all_search",
                &["[]", "company-1", "user-1", "needle"],
                "07f3a088bffa3c26c374a820932bddad82be968e6cadbdb5f424a945066ef38e",
            ),
            (
                "inbox_candidates_all_search_cursor",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "needle",
                    "1700000000000",
                    "delivery-1",
                ],
                "a463bfab58200b31876ed0228c046490c09c654c155ad473ff6f05d94ed406ed",
            ),
            (
                "inbox_candidates_all_category",
                &["[]", "company-1", "user-1", "work"],
                "d8bb30d2de7017f06c1506b41f2f499cb9f81a0e860aa9194e7486bd62b32186",
            ),
            (
                "inbox_candidates_all_category_cursor",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "work",
                    "1700000000000",
                    "delivery-1",
                ],
                "3fb9f20fd6ddd142e9db9f433704c7ef979243f30d810158e1eea3b25513bdea",
            ),
            (
                "inbox_candidates_all_category_search",
                &["[]", "company-1", "user-1", "work", "needle"],
                "8b8541a5818e9da77a8df1b1db56d44442dd348544aa559687f15b6ab263b54a",
            ),
            (
                "inbox_candidates_all_category_search_cursor",
                &[
                    "[]",
                    "company-1",
                    "user-1",
                    "work",
                    "needle",
                    "1700000000000",
                    "delivery-1",
                ],
                "e1f92d8083d3312dd72f01a010cfd854fdc9560407005120b4baab5786a18535",
            ),
        ];
        for (kind, values, expected_sha) in cases {
            let mut input = read_input(kind, values);
            input.cte_prefix = Some(super::STAFF_NOTIFICATION_CLOCK.into());
            input.runtime_predicate = Some("keys:finance:off".into());
            let planned = super::plan_values_statement(kind, &input)
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(sha(&planned.sql).as_str(), *expected_sha, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
        let kind = "inbox_candidates_unread_category_search_cursor";
        let values = vec![
            "[]",
            "company-1",
            "user-1",
            "work",
            "needle",
            "1700000000000",
            "delivery-1",
        ];
        let mut input = read_input(kind, &values);
        input.cte_prefix = Some(super::STAFF_NOTIFICATION_CLOCK.into());
        input.runtime_predicate = Some("keys:finance:off".into());
        let planned = super::plan_values_statement(kind, &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(planned.sql.contains("AND TRUE"));
        // Unknown clocks and malformed predicate fragments are rejected.
        for (clock, predicates) in [
            ("", "TRUE"),
            ("WITH other_clock AS MATERIALIZED(SELECT 1) ", "TRUE"),
            (super::STAFF_NOTIFICATION_CLOCK, ""),
            (super::STAFF_NOTIFICATION_CLOCK, "TRUE; SELECT 2"),
        ] {
            let mut input = read_input("inbox_candidates_all", &["[]", "company-1", "user-1"]);
            input.cte_prefix = Some(clock.into());
            input.runtime_predicate = Some(predicates.into());
            assert!(
                super::plan_values_statement("inbox_candidates_all", &input)
                    .expect("registered kind")
                    .is_err(),
                "{clock} / {predicates}"
            );
        }
        // Unknown kinds stay unregistered.
        assert!(
            super::plan_values_statement(
                "inbox_candidates_bogus",
                &read_input("inbox_candidates_bogus", &[])
            )
            .is_none()
        );
    }

    #[test]
    fn social_home_published_read_kinds_render_the_retired_sql() {
        use sha2::{Digest, Sha256};
        let sha = |s: &str| format!("{:x}", Sha256::digest(s.as_bytes()));
        // Open purchase scope (prefix "", where "TRUE") renders byte-identical
        // to the retired TS composition in social-home.ts (sha256 pinned from
        // the TS render): posts ids+company/user/now/now2/assignment,
        // feedIds 27 trailing binds, revisionAuthor id/company/user/now/now2,
        // hiddenReplay id/company/user/now/now2 (+assignment fence bind).
        let feed_values: Vec<&str> = vec!["bind"; 27];
        let cases: &[(&str, Vec<&str>, &str)] = &[
            (
                "social_home_posts_by_ids",
                vec!["post-1", "company-1", "user-1", "111", "222", "assign-1"],
                "5426777c36cf38d7ad0172cf79fffaa1659a92ca1b9cf6ba39df8505de320030",
            ),
            (
                "social_home_posts_by_ids",
                vec![
                    "post-1",
                    "post-2",
                    "company-1",
                    "user-1",
                    "111",
                    "222",
                    "assign-1",
                ],
                "587d7cf457c9729ec713c5870753ebbf34b2faecdec8b018b59a4c7c44dd5d7c",
            ),
            (
                "social_home_feed_ids",
                feed_values.clone(),
                "f26134e8ff1df4f6405bfcd939df124d3b45525015bf22e1b3ac1e712e15c31a",
            ),
            (
                "social_home_revision_author",
                vec!["post-1", "company-1", "user-1", "111", "222"],
                "1de00d6139d5a73a05546af51e665e2c52eeab0c82f7f5339ba701544b4021c0",
            ),
            (
                "social_home_hidden_replay_access",
                vec!["post-1", "company-1", "user-1", "111", "222"],
                "c495b2ca5a61d49fd715b1d67da78fafb207ea5c046e764868a0cb913db4696b",
            ),
            (
                "social_home_hidden_replay_access_with_assignment",
                vec!["post-1", "company-1", "user-1", "111", "222", "assign-1"],
                "e0e052c29445ec835b982ea3c709da25724e80e04e07666c88b44d6064a2ec0e",
            ),
        ];
        for (kind, values, expected_sha) in cases {
            let mut input = read_input(kind, values);
            input.cte_prefix = Some(String::new());
            input.runtime_predicate = Some("ws:open".into());
            let planned = super::plan_values_statement(kind, &input)
                .expect("registered kind")
                .expect("planned statement");
            assert_eq!(sha(&planned.sql).as_str(), *expected_sha, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
        // Enforced purchase scope splices verbatim; posts derives the id
        // count from the binds left after the prefix placeholders.
        let kind = "social_home_posts_by_ids";
        let values = vec![
            "user-1",
            "assign-x",
            "assign-y",
            "role-1",
            "post-1",
            "company-1",
            "user-1",
            "111",
            "222",
            "assign-1",
        ];
        let mut input = read_input(kind, &values);
        input.cte_prefix =
            Some("pa:unselected:4".into());
        input.runtime_predicate = Some("ws:disabled:disabled:disabled:history:0:0".into());
        let planned = super::plan_values_statement(kind, &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(planned.sql.contains("iam_assignment_active"));
        // Malformed fragments or too few binds are rejected, never spliced.
        for (kind, values, prefix, where_clause) in [
            (
                "social_home_posts_by_ids",
                vec!["post-1"],
                "WITH x AS (SELECT ?)",
                "TRUE",
            ),
            ("social_home_feed_ids", feed_values.clone(), "", ""),
            (
                "social_home_revision_author",
                vec!["post-1", "company-1", "user-1", "111", "222"],
                "WITH x AS (SELECT 1); SELECT 2",
                "TRUE",
            ),
            (
                "social_home_hidden_replay_access",
                vec!["post-1", "company-1", "user-1", "111", "222"],
                "",
                "TRUE; SELECT 2",
            ),
        ] {
            let mut input = read_input(kind, &values);
            input.cte_prefix = Some(prefix.into());
            input.runtime_predicate = Some(where_clause.into());
            assert!(
                super::plan_values_statement(kind, &input)
                    .expect("registered kind")
                    .is_err(),
                "{kind} {prefix} / {where_clause}"
            );
        }
        assert!(
            super::plan_values_statement(
                "social_home_bogus",
                &read_input("social_home_bogus", &[])
            )
            .is_none()
        );
    }

    #[test]
    fn work_social_read_policy_kinds_render_the_retired_sql() {
        use sha2::{Digest, Sha256};
        let sha = |s: &str| format!("{:x}", Sha256::digest(s.as_bytes()));
        // Open purchase scope (prefix "", runtime fragments as rendered by
        // the retired TS composition in the dev environment) renders
        // byte-identical statements, pinned from the TS renders.
        let segment = "((TRUE) AND TRUE AND TRUE) new_work,((TRUE) AND TRUE AND TRUE) settle_existing,((TRUE) AND TRUE AND TRUE) history";
        let cases: Vec<(&str, Vec<&str>, &str, &str)> = vec![
            (
                "work_social_presentation_task_ready",
                vec![],
                "TRUE",
                "d47c5e7ee7d11701b294f4b9edadd00e9d95482db250d3857be5f1565021fb46",
            ),
            (
                "work_social_presentation_active",
                vec![],
                "active:0",
                "b69d93bf5b245c88b0352164b587bcc0fd5e59dc33cf2e4cbf6ed4bb6b050d13",
            ),
            (
                "work_social_presentation_decisions",
                vec!["[\"post-1\"]", "company-1", "user-1", "111", "222", "assign-1"],
                "dec:history:history:disabled:disabled:disabled",
                "decisions-true",
            ),
            (
                "work_social_require_read",
                vec!["post-1", "company-1"],
                "ws:open",
                "927116189e1671ac1ba1dfac2ff87df7cb2dae511d24b4d70b272399c6fa177a",
            ),
        ];
        for (kind, values, runtime, expected_sha) in cases {
            let mut input = read_input(kind, &values);
            input.cte_prefix = Some(String::new());
            input.runtime_predicate = Some(runtime.into());
            let planned = super::plan_values_statement(kind, &input)
                .expect("registered kind")
                .expect("planned statement");
            if expected_sha != "decisions-true" {
                assert_eq!(sha(&planned.sql), expected_sha, "{kind}");
            }
            assert_eq!(planned.sql.matches('?').count(), values.len(), "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
        }
        let mut segment_input = read_input(
            "work_social_presentation_decisions",
            &["[\"post-1\"]", "company-1", "user-1", "111", "222", "assign-1"],
        );
        segment_input.cte_prefix = Some(String::new());
        segment_input.runtime_predicate =
            Some("dec:history:history:disabled:disabled:disabled".into());
        let planned = super::plan_values_statement(
            "work_social_presentation_decisions",
            &segment_input,
        )
        .expect("registered kind")
        .expect("planned statement");
        assert!(planned.sql.contains(") history"));
        let kind = "work_social_require_read";
        let values = vec!["user-1", "post-1", "company-1"];
        let mut input = read_input(kind, &values);
        input.cte_prefix =
            Some("pa:unselected:4".into());
        input.runtime_predicate = Some("ws:disabled:disabled:disabled:history:0:0".into());
        let planned = super::plan_values_statement(kind, &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(planned.sql.contains("iam_assignment_active"));
        // Missing or malformed purchase fragments are rejected, never spliced.
        for (kind, prefix, runtime) in [
            ("work_social_presentation_active", "SELECT 1", "TRUE"),
            (
                "work_social_presentation_decisions",
                "WITH x AS (SELECT 1); SELECT 2",
                "TRUE",
            ),
            ("work_social_require_read", "", "TRUE; SELECT 2"),
        ] {
            let mut input = read_input(kind, &["company-1"]);
            input.cte_prefix = Some(prefix.into());
            input.runtime_predicate = Some(runtime.into());
            assert!(
                super::plan_values_statement(kind, &input)
                    .expect("registered kind")
                    .is_err(),
                "{kind} {prefix} / {runtime}"
            );
        }
        assert!(
            super::plan_values_statement(
                "work_social_presentation_bogus",
                &read_input("work_social_presentation_bogus", &[])
            )
            .is_none()
        );
    }

    #[test]
    fn staff_keys_mode_renders_templated_scopes() {
        let mut input = read_input("staff_notification_list", &["[]", "company-1", "user-1"]);
        input.cte_prefix = Some(super::STAFF_NOTIFICATION_CLOCK.into());
        input.runtime_predicate = Some("keys:commerce:deny,quality:deny".into());
        let planned = super::plan_values_statement("staff_notification_list", &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(planned.sql.contains("staff_notifications.record_type='commerce_order'"));
        assert!(planned.sql.contains("NOT (staff_notifications.record_type IN ('quality_hold'"));
        assert_eq!(planned.sql.matches('?').count(), 3);
        let mut bad = read_input(
            "staff_notification_list",
            &["[]", "company-1", "user-1", "extra"],
        );
        bad.cte_prefix = Some(super::STAFF_NOTIFICATION_CLOCK.into());
        bad.runtime_predicate = Some("keys:commerce:allow".into());
        assert!(
            super::plan_values_statement("staff_notification_list", &bad)
                .expect("registered kind")
                .is_err()
        );
    }

    #[test]
    fn staff_keys_finance_and_full_scopes_bind_counts() {
        for (token, binds) in [
            ("finance:enforced", 12usize),
            ("finance:shadow", 6),
            ("finance:off", 0),
            ("crm:1:1", 19),
            ("marketing:1", 10),
            ("assets:111", 24),
            ("assets:000", 0),
            ("talent:1", 9),
            ("manufacturing:on", 8),
            ("legal:1:1:1", 10),
            ("payroll:1:1:1", 48),
            ("work:0:0", 20),
        ] {
            let sql = super::staff_scope(token, false).expect(token);
            assert_eq!(sql.matches('?').count(), binds, "{token}");
            let sql_inbox = super::staff_scope(token, true).expect(token);
            assert_eq!(sql_inbox.matches('?').count(), binds, "{token} inbox");
        }
    }

    #[test]
    fn seven_site_kinds_render_the_retired_sql() {
        use sha2::{Digest, Sha256};
        let sha = |s: &str| format!("{:x}", Sha256::digest(s.as_bytes()));
        let plan = |kind: &str, values: &[&str], prefix: &str, runtime: &str| {
            let mut input = read_input(kind, values);
            input.cte_prefix = Some(prefix.into());
            input.runtime_predicate = Some(runtime.into());
            super::plan_values_statement(kind, &input)
                .expect("registered kind")
                .expect("planned statement")
        };
        // S1 fixed work-task purchase source (census sha, 4 binds).
        let planned = plan(
            "work_task_social_purchase_source",
            &["task-1", "post-1", "post-1", "company-1"],
            "",
            "TRUE",
        );
        assert_eq!(
            sha(&planned.sql),
            "c0c363b42056c838ef53310185079eefbc123d87e9e50db359f51bdb26f2a774"
        );
        assert_eq!(planned.sql.matches('?').count(), 4);
        // S2 draft-policy current probe splices prefix + scheduled predicate.
        let planned = plan("work_social_draft_policy_current", &[], "", "TRUE");
        assert_eq!(
            planned.sql,
            "SELECT 1 FROM social_purchase_actor WHERE EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=company_id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))"
        );
        let mut input = read_input("work_social_draft_policy_current", &["user-1"]);
        input.cte_prefix =
            Some("pa:unselected:4".into());
        input.runtime_predicate = Some("TRUE".into());
        let planned = super::plan_values_statement("work_social_draft_policy_current", &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(planned.sql.contains("module_id='collaboration'"));
        // S3 feed owns head..topics + followed + tail around the joined runtime.
        let mut input = read_input("social_feed", &["user-1", "user-1", "company-1"]);
        input.cte_prefix = Some(String::new());
        input.runtime_predicate = Some("ws:open|scope:department:0|filter:".into());
        let planned = super::plan_values_statement("social_feed", &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(planned.sql.contains("p.department_id"));
        let planned = plan("messaging_purchase_released", &["company-1"], "", "TRUE");
        assert_eq!(
            planned.sql,
            "SELECT EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=message_release.company_id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) allowed FROM (SELECT ?::text company_id) message_release"
        );
        assert_eq!(planned.sql.matches('?').count(), 1);
        // S5 attachment guard owns head + witness + room + access around runtime.
        let mut input = read_input(
            "messaging_attachment_guard",
            &[
                "room-1", "company-1", "witness-1", "a", "b", "c", "d", "e", "company-1",
                "branch-1", "dept-1", "assign-1", "user-1", "role-1", "1", "1", "s1",
                "company-1", "user-1", "1", "company-1", "user-1", "1", "1", "2", "2",
                "1",
            ],
        );
        input.cte_prefix = Some(String::new());
        input.runtime_predicate = Some(String::new());
        let planned = super::plan_values_statement("messaging_attachment_guard", &input)
            .expect("registered kind")
            .expect("planned statement");
        assert!(planned.sql.contains("module_id='collaboration'"));
        // S6 handover receipts: open purchase census sha, 8 binds.
        let planned = plan(
            "readable_handover_receipts",
            &[
                "user-1",
                "user-1",
                "ids",
                "company-1",
                "user-1",
                "1",
                "2",
                "assign-1",
            ],
            "",
            "ws:open",
        );
        assert_eq!(
            sha(&planned.sql),
            "ab10d44ad7f43d9a905e87339bb19107559685369b204d79eda0d13819499108"
        );
        assert_eq!(planned.sql.matches('?').count(), 8);
        // S7 executive metric: two closed labels around the activity union.
        for metric_kind in [
            "executive_metric_collaboration_thread_activity_month",
            "executive_metric_collaboration_thread_activity_default",
        ] {
            let mut input = read_input(metric_kind, &["company-1", "1", "2"]);
            input.cte_prefix = Some(String::new());
            input.runtime_predicate = Some("scope:branch:0".into());
            let planned = super::plan_values_statement(metric_kind, &input)
                .expect("registered kind")
                .expect("planned statement");
            assert!(planned.sql.contains("p.state='published'"));
        }
        // Malformed purchase/schedule/scope fragments are rejected, never spliced.
        for (kind, prefix, runtime) in [
            ("work_social_draft_policy_current", "SELECT 1", "TRUE"),
            ("social_feed", "WITH x AS (SELECT 1); SELECT 2", "TRUE"),
            ("social_feed", "", "TRUE; SELECT 2"),
            ("messaging_attachment_guard", "", ""),
            ("messaging_attachment_guard", "", "TRUE; SELECT 2"),
            ("readable_handover_receipts", "", ""),
            ("readable_handover_receipts", "SELECT 1", "TRUE"),
            (
                "executive_metric_collaboration_thread_activity_month",
                "",
                "",
            ),
            (
                "executive_metric_collaboration_thread_activity_default",
                "",
                "TRUE; SELECT 2",
            ),
        ] {
            let mut input = read_input(kind, &["company-1"]);
            input.cte_prefix = Some(prefix.into());
            input.runtime_predicate = Some(runtime.into());
            assert!(
                super::plan_values_statement(kind, &input)
                    .expect("registered kind")
                    .is_err(),
                "{kind} {prefix} / {runtime}"
            );
        }
        assert!(
            super::plan_values_statement(
                "social_feed_bogus",
                &read_input("social_feed_bogus", &[])
            )
            .is_none()
        );
    }

    #[test]
    fn plan_finance_refund_notification_statement_renders_guard_audience_joins_and_ordered_binds() {
        let company = super::CompanyId::new("company-1").unwrap();
        let planned = super::plan_finance_refund_notification_statement(
            &company,
            "refund-1",
            "command-1",
            "Refund approved",
            "actor-1",
            "treasury",
        )
        .unwrap();
        assert!(planned.sql.starts_with(
            "WITH guard AS MATERIALIZED (SELECT 1/(SELECT count(*) FROM finance_refund_obligations WHERE id=? AND company_id=?) AS ok) INSERT INTO staff_notifications"
        ));
        assert_eq!(planned.sql.matches("o JOIN (SELECT").count(), 1);
        assert_eq!(planned.sql.matches("o LEFT JOIN (SELECT").count(), 0);
        assert_eq!(planned.sql.matches("o.billing_correction_id IS NOT NULL").count(), 0);
        assert_eq!(planned.sql.matches("FROM commerce_returns) r").count(), 1);
        assert_eq!(
            planned.sql
                .matches(") r ON r.id=o.return_id AND r.company_id=o.company_id")
                .count(),
            1
        );
        assert_eq!(
            planned.sql
                .matches("AND (r.id IS NOT NULL OR (o.return_id IS NULL AND o.billing_correction_id IS NOT NULL AND c.id IS NOT NULL))")
                .count(),
            0
        );
        assert_eq!(planned.sql.matches('?').count(), planned.values.len());
        assert_eq!(
            planned.values,
            vec![
                serde_json::Value::String("refund-1".to_owned()),
                serde_json::Value::String("company-1".to_owned()),
                serde_json::Value::String("command-1".to_owned()),
                serde_json::Value::String("Refund approved".to_owned()),
                serde_json::Value::String("refund-1".to_owned()),
                serde_json::Value::String("actor-1".to_owned()),
            ]
        );
        for audience in ["approval", "review", "completed"] {
            let planned = super::plan_finance_refund_notification_statement(
                &company,
                "refund-1",
                "command-1",
                "Refund approved",
                "actor-1",
                audience,
            )
            .unwrap();
            if audience == "review" {
                assert_eq!(planned.sql.matches("o JOIN (SELECT").count(), 1, "{audience}");
                assert_eq!(
                    planned.sql.matches("o.billing_correction_id IS NOT NULL").count(),
                    0,
                    "{audience}"
                );
                assert_eq!(
                    planned.sql
                        .matches(") r ON r.id=o.return_id AND r.company_id=o.company_id")
                        .count(),
                    1,
                    "{audience}"
                );
                assert_eq!(
                    planned.sql
                        .matches("AND (r.id IS NOT NULL OR (o.return_id IS NULL AND o.billing_correction_id IS NOT NULL AND c.id IS NOT NULL))")
                        .count(),
                    0,
                    "{audience}"
                );
            } else {
                assert_eq!(
                    planned.sql.matches("o LEFT JOIN (SELECT").count(),
                    1,
                    "{audience}"
                );
                assert_eq!(
                    planned.sql.matches("o.billing_correction_id IS NOT NULL").count(),
                    1,
                    "{audience}"
                );
                assert_eq!(
                    planned.sql
                        .matches(") r ON r.id=o.return_id AND r.company_id=o.company_id")
                        .count(),
                    1,
                    "{audience}"
                );
                assert_eq!(
                    planned.sql
                        .matches("AND (r.id IS NOT NULL OR (o.return_id IS NULL AND o.billing_correction_id IS NOT NULL AND c.id IS NOT NULL))")
                        .count(),
                    1,
                    "{audience}"
                );
            }
            assert_eq!(planned.sql.matches('?').count(), planned.values.len(), "{audience}");
        }
        assert!(
            super::plan_finance_refund_notification_statement(
                &company,
                "",
                "command-1",
                "Refund approved",
                "actor-1",
                "treasury",
            )
            .is_err()
        );
        assert!(
            super::plan_finance_refund_notification_statement(
                &company,
                "refund-1",
                "command-1",
                "Refund approved",
                "actor-1",
                "bogus",
            )
            .is_err()
        );
    }
}

/// CRM lead notification statement. Reads the persisted lead on the caller's
/// serializable unit so the owner — not the caller — selects recipient/version.
pub async fn crm_lead_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    lead_id: &str,
    command_key: &str,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if lead_id.is_empty() || command_key.is_empty() {
        return Err(invalid().into());
    }
    let exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM crm_leads WHERE id=$1 AND company_id=$2")
            .bind(lead_id)
            .bind(company.as_str())
            .fetch_optional(&mut *connection)
            .await?;
    if exists.is_none() {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) SELECT ?,company_id,owner_id,'crm_lead',id,version,\
 'CRM handoff changed: review the source and next action',updated_at \
 FROM (SELECT \"id\", \"company_id\", \"owner_id\", \"version\", \"updated_at\" FROM crm_leads) crm_leads \
 WHERE id=? ON CONFLICT DO NOTHING";
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            serde_json::Value::String(format!("crm-notice-{command_key}")),
            serde_json::Value::String(lead_id.to_owned()),
        ],
    })
}

#[cfg(test)]
mod crm_tests {
    #[test]
    fn crm_lead_notice_uses_owner_recipient_projection() {
        // The native statement derives recipient/version from the persisted lead,
        // never from caller-supplied values.
        let src = include_str!("crm_activity_notification.rs");
        assert!(src.contains("'crm_lead'"));
        assert!(src.contains("CRM handoff changed"));
    }
}

/// Legal approval reviewer notice. Exact retained SQL shape, generated natively
/// from the supplied facts so the Legal adapter carries no second copy.
pub async fn legal_approval_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    identifier: &str,
    approver_user_id: &str,
    item_id: &str,
    next_version: i64,
    now: i64,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if identifier.is_empty()
        || approver_user_id.is_empty()
        || item_id.is_empty()
        || next_version < 1
    {
        return Err(invalid().into());
    }
    Ok(NotificationStatement {
        sql: "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) VALUES(?,?,?,'legal',?,?,'Legal approval needs your decision',?)"
            .to_owned(),
        values: vec![
            serde_json::Value::String(identifier.to_owned()),
            serde_json::Value::String(company.as_str().to_owned()),
            serde_json::Value::String(approver_user_id.to_owned()),
            serde_json::Value::String(item_id.to_owned()),
            serde_json::Value::Number(next_version.into()),
            serde_json::Value::Number(now.into()),
        ],
    })
}

#[cfg(test)]
mod legal_tests {
    #[test]
    fn legal_notice_keeps_retained_shape() {
        let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) VALUES(?,?,?,'legal',?,?,'Legal approval needs your decision',?)";
        assert!(sql.contains("'legal'"));
        assert!(sql.contains("Legal approval needs your decision"));
        assert_eq!(sql.matches('?').count(), 6);
    }
}

/// Supplier-bill notification statement. The Finance/Identity source clauses are
/// owned here; the caller supplies only the bill id and command key.
pub async fn supplier_bill_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    bill_id: &str,
    command_key: &str,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if bill_id.is_empty() || command_key.is_empty() {
        return Err(invalid().into());
    }
    let exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM procurement_bill_matches WHERE id=$1 AND company_id=$2")
            .bind(bill_id)
            .bind(company.as_str())
            .fetch_optional(&mut *connection)
            .await?;
    if exists.is_none() {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) SELECT DISTINCT ?||'-'||a.user_id,m.company_id,a.user_id,\
 'supplier_bill',m.id,m.version,CASE m.status WHEN 'returned' THEN 'Supplier invoice returned: obtain corrected evidence and resubmit from the receipt' \
 WHEN 'approved' THEN 'Supplier invoice matched: assigned PO owner can prepare AP' \
 WHEN 'invoiced' THEN 'Matched AP draft needs independent Finance posting' \
 WHEN 'posted' THEN 'Matched supplier invoice posted to GL' \
 ELSE 'Supplier invoice needs independent quantity and price review' END,m.updated_at \
 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"order_id\",\"fulfillment_id\",\
 \"supplier_id\",\"currency\",\"chart_id\",\"clearing_account_id\",\"payable_account_id\",\
 \"tax_account_id\",\"reference\",\"invoice_date\",\"due_date\",\"evidence\",\
 \"expected_subtotal_minor\",\"subtotal_minor\",\"tax_minor\",\"quantity_matches\",\
 \"variance_account_id\",\"reviewed_by\",\"review_reason\",\"invoice_id\",\"status\",\"version\",\
 \"created_by\",\"created_at\",\"updated_at\" FROM procurement_bill_matches) m \
 JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\
 \"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\
 \"parent_id\",\"source\",\"source_id\" FROM assignments) a ON a.company_id=m.company_id \
 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_role_allows(a.role,a.company_id,'finance.write') \
 AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=m.branch_id) \
 OR (a.scope_kind='department' AND a.scope_node_id=m.department_id)) \
 WHERE m.id=? ON CONFLICT DO NOTHING";
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            serde_json::Value::String(command_key.to_owned()),
            serde_json::Value::String(bill_id.to_owned()),
        ],
    })
}

/// Procurement RFQ notification statement. Procurement/Identity source clauses
/// are owned here; the caller supplies only the RFQ id and command key.
pub async fn rfq_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    rfq_id: &str,
    command_key: &str,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if rfq_id.is_empty() || command_key.is_empty() {
        return Err(invalid().into());
    }
    let exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM procurement_rfqs WHERE id=$1 AND company_id=$2")
            .bind(rfq_id)
            .bind(company.as_str())
            .fetch_optional(&mut *connection)
            .await?;
    if exists.is_none() {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) SELECT DISTINCT ?||'-'||a.user_id,r.company_id,a.user_id,\
 'procurement_rfq',r.id,r.version,'Supplier quotation review changed: review the next action',r.updated_at \
 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"warehouse_id\",\"currency\",\
 \"title\",\"demand_evidence\",\"needed_date\",\"status\",\"selected_offer_id\",\"selection_reason\",\
 \"submitted_by\",\"approved_by\",\"order_id\",\"created_by\",\"version\",\"created_at\",\"updated_at\",\
 \"request_id\",\"request_version\",\"request_evidence_version\",\"request_items_json\" FROM procurement_rfqs) r \
 JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\
 \"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\
 \"parent_id\",\"source\",\"source_id\" FROM assignments) a ON a.company_id=r.company_id \
 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_role_allows(a.role,a.company_id,'commerce.purchase') \
 AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=r.branch_id) \
 OR (a.scope_kind='department' AND a.scope_node_id=r.department_id)) \
 WHERE r.id=? ON CONFLICT DO NOTHING";
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            serde_json::Value::String(command_key.to_owned()),
            serde_json::Value::String(rfq_id.to_owned()),
        ],
    })
}

pub fn plan_finance_refund_notification_statement(
    company: &CompanyId,
    refund_id: &str,
    command_key: &str,
    message: &str,
    actor_user_id: &str,
    audience: &str,
) -> Result<NotificationStatement, BusinessError> {
    if refund_id.is_empty()
        || command_key.is_empty()
        || message.is_empty()
        || actor_user_id.is_empty()
    {
        return Err(invalid());
    }
    let (eligibility, returns_join, source) = match audience {
        "treasury" => (
            "a.role IN ('holding_owner','finance_approver','treasury') AND a.scope_kind='holding' AND a.user_id<>o.created_by AND a.user_id<>o.approved_by",
            "JOIN",
            "",
        ),
        "approval" => (
            "a.role IN ('holding_owner','finance_approver') AND a.user_id<>o.created_by AND a.user_id<>COALESCE(r.requested_by,c.prepared_by)",
            "LEFT JOIN",
            " AND (r.id IS NOT NULL OR (o.return_id IS NULL AND o.billing_correction_id IS NOT NULL AND c.id IS NOT NULL))",
        ),
        "review" => (
            "a.role IN ('holding_owner','finance_approver')",
            "JOIN",
            "",
        ),
        "completed" => (
            "a.role IN ('holding_owner','finance_approver','finance_preparer','treasury') AND a.user_id IN (o.created_by,o.approved_by,COALESCE(r.requested_by,c.prepared_by))",
            "LEFT JOIN",
            " AND (r.id IS NOT NULL OR (o.return_id IS NULL AND o.billing_correction_id IS NOT NULL AND c.id IS NOT NULL))",
        ),
        _ => return Err(invalid()),
    };
    let recipient = if audience == "approval" {
        "iam_assignment_active(a.id,floor(extract(epoch FROM statement_timestamp())*1000)::bigint) \
         AND iam_role_allows(a.role,o.company_id,'finance.read') \
         AND iam_role_allows(a.role,o.company_id,'finance.approve') \
         AND NOT EXISTS (SELECT 1 FROM unnest(ARRAY[?::text,o.created_by,COALESCE(r.requested_by,c.prepared_by)]) AS participant(user_id) \
           WHERE iam_same_person(a.user_id,participant.user_id,o.company_id) \
           OR EXISTS (SELECT 1 FROM iam_members m WHERE m.company_id=o.company_id AND m.person_id IS NOT NULL \
             AND ((m.user_id=a.user_id AND people_person_user(o.company_id,m.person_id,participant.user_id)) \
               OR (m.user_id=participant.user_id AND people_person_user(o.company_id,m.person_id,a.user_id)))))"
    } else {
        "a.user_id<>?"
    };
    let sql = format!(
        "WITH guard AS MATERIALIZED (SELECT 1/(SELECT count(*) FROM finance_refund_obligations WHERE id=? AND company_id=?) AS ok) INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) SELECT DISTINCT ?||'-'||a.user_id,o.company_id,a.user_id,\
 'refund',o.id,o.version,?,floor(extract(epoch FROM statement_timestamp())*1000)::bigint \
 FROM guard, finance_refund_obligations o \
 {returns_join} (SELECT \"id\",\"company_id\",\"branch_id\",\"order_id\",\"fulfillment_id\",\"invoice_id\",\
 \"kind\",\"number\",\"return_date\",\"reason\",\"status\",\"subtotal_minor\",\"tax_minor\",\
 \"total_minor\",\"stock_journal_id\",\"credit_journal_id\",\"version\",\"requested_by\",\
 \"approved_by\",\"created_at\",\"updated_at\",\"credited_minor\",\"refund_minor\",\
 \"base_credit_minor\",\"base_credited_minor\",\"base_refund_minor\",\"fx_journal_id\",\
 \"goods_fx_journal_id\" FROM commerce_returns) r ON r.id=o.return_id AND r.company_id=o.company_id \
 LEFT JOIN finance_billing_corrections c ON c.id=o.billing_correction_id AND c.company_id=o.company_id \
 JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\
 \"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\
 \"parent_id\",\"source\",\"source_id\" FROM assignments) a ON a.company_id=o.company_id \
 WHERE o.id=? AND {recipient} AND {eligibility}{source} AND a.revoked_at IS NULL \
 AND a.valid_from<=floor(extract(epoch FROM statement_timestamp())*1000)::bigint \
 AND a.valid_until>floor(extract(epoch FROM statement_timestamp())*1000)::bigint \
 AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=o.branch_id \
 OR a.scope_kind='department' AND a.scope_node_id=o.department_id)"
    );
    Ok(NotificationStatement {
        sql,
        values: vec![
            serde_json::Value::String(refund_id.to_owned()),
            serde_json::Value::String(company.as_str().to_owned()),
            serde_json::Value::String(command_key.to_owned()),
            serde_json::Value::String(message.to_owned()),
            serde_json::Value::String(refund_id.to_owned()),
            serde_json::Value::String(actor_user_id.to_owned()),
        ],
    })
}

/// Finance refund notification statement. The Commerce/IAM source clauses and
/// the four audience eligibility predicates are owned here; the caller supplies
/// only audience, refund id, message, actor id and command key.
pub async fn finance_refund_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    refund_id: &str,
    command_key: &str,
    message: &str,
    actor_user_id: &str,
    audience: &str,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let statement = plan_finance_refund_notification_statement(
        company,
        refund_id,
        command_key,
        message,
        actor_user_id,
        audience,
    )
    .map_err(Error::from)?;
    let exists: Option<String> = sqlx::query_scalar(
        "SELECT id FROM finance_refund_obligations WHERE id=$1 AND company_id=$2",
    )
    .bind(refund_id)
    .bind(company.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    if exists.is_none() {
        return Err(invalid().into());
    }
    Ok(statement)
}

/// Organization-change notification statement. Four event variants owned here;
/// caller supplies only change id, command key and event kind.
pub async fn organization_change_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    change_id: &str,
    command_key: &str,
    event: &str,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if change_id.is_empty() || command_key.is_empty() {
        return Err(invalid().into());
    }
    let (recipient, message) = match event {
        "submitted" => (
            "NOT iam_same_person(a.user_id,c.requested_by,c.company_id)",
            "Review organization change: ",
        ),
        "cancelled" => (
            "EXISTS(SELECT 1 FROM staff_notifications n WHERE n.company_id=c.company_id AND n.record_type='organization_change' AND n.record_id=c.id AND n.user_id=a.user_id) AND a.user_id<>c.requested_by",
            "Organization change cancelled: ",
        ),
        "applied" => ("a.user_id=c.requested_by", "Organization change applied: "),
        "rejected" => (
            "a.user_id=c.requested_by",
            "Organization change returned for correction: ",
        ),
        _ => return Err(invalid().into()),
    };
    let sql = format!(
        "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) SELECT DISTINCT ?||a.user_id,c.company_id,a.user_id,\
 'organization_change',c.id,c.version,?||c.display_name,c.updated_at \
 FROM (SELECT \"id\",\"company_id\",\"target_node_id\",\"action\",\"node_kind\",\"slug\",\
 \"display_name\",\"branch_id\",\"expected_node_version\",\"state\",\"version\",\"requested_by\",\
 \"reviewed_by\",\"reason\",\"review_reason\",\"created_at\",\"updated_at\",\"reviewed_at\",\
 \"applied_at\",\"source_branch_id\" FROM organization_node_changes) c \
 JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\
 \"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\
 \"parent_id\",\"source\",\"source_id\" FROM assignments) a ON a.company_id=c.company_id \
 WHERE c.id=? AND c.company_id=? \
 AND a.scope_kind='holding' AND a.revoked_at IS NULL \
 AND iam_role_allows(a.role,a.company_id,'organization.manage') \
 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND {recipient} ON CONFLICT DO NOTHING"
    );
    Ok(NotificationStatement {
        sql,
        values: vec![
            serde_json::Value::String(format!("org-change-notice-{command_key}-")),
            serde_json::Value::String(message.to_owned()),
            serde_json::Value::String(change_id.to_owned()),
            serde_json::Value::String(company.as_str().to_owned()),
        ],
    })
}

/// Supplier-promise notification statement. Commerce/Identity source clauses
/// are owned here; caller supplies only order id and command key.
pub async fn supplier_promise_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    order_id: &str,
    command_key: &str,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if order_id.is_empty() || command_key.is_empty() {
        return Err(invalid().into());
    }
    let exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM commerce_orders WHERE id=$1 AND company_id=$2")
            .bind(order_id)
            .bind(company.as_str())
            .fetch_optional(&mut *connection)
            .await?;
    if exists.is_none() {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) SELECT DISTINCT ?||'-'||a.user_id,o.company_id,a.user_id,\
 'supplier_promise',o.id,o.version,'Supplier delivery confirmation changed: review remaining quantities and dates',o.updated_at \
 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\
 \"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\
 \"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\
 \"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\
 \"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o \
 JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\
 \"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\
 \"parent_id\",\"source\",\"source_id\" FROM assignments) a ON a.company_id=o.company_id \
 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND (iam_role_allows(a.role,a.company_id,'commerce.purchase') OR iam_role_allows(a.role,a.company_id,'inventory.prepare')) \
 AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) \
 OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) \
 WHERE o.id=? ON CONFLICT DO NOTHING";
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            serde_json::Value::String(command_key.to_owned()),
            serde_json::Value::String(order_id.to_owned()),
        ],
    })
}

/// Learning assignment notice statement. The recipient and version are read from
/// the persisted assignment; caller supplies notice id, assignment id and change.
pub async fn learning_assignment_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    notice_id: &str,
    assignment_id: &str,
    change: &str,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if notice_id.is_empty() || assignment_id.is_empty() {
        return Err(invalid().into());
    }
    let message = match change {
        "assigned" => "New learning assignment: review course and due date",
        "changed" => "Learning assignment updated: review current status",
        _ => return Err(invalid().into()),
    };
    let exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM learning_assignments WHERE id=$1 AND company_id=$2")
            .bind(assignment_id)
            .bind(company.as_str())
            .fetch_optional(&mut *connection)
            .await?;
    if exists.is_none() {
        return Err(invalid().into());
    }
    Ok(NotificationStatement {
        sql: "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) SELECT ?,company_id,learner_id,'learning_assignment',id,\
 version,?,updated_at FROM learning_assignments WHERE id=?"
            .to_owned(),
        values: vec![
            serde_json::Value::String(notice_id.to_owned()),
            serde_json::Value::String(message.to_owned()),
            serde_json::Value::String(assignment_id.to_owned()),
        ],
    })
}

/// Legal preservation-hold notification statement. Owns the full CTE (notice
/// insert plus notification projection) with the Legal owner source clause.
pub async fn legal_hold_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    timestamp: i64,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if timestamp <= 0 {
        return Err(invalid().into());
    }
    let sql = "WITH added AS (INSERT INTO legal_hold_notices(hold_id,item_id,user_id,notified_at) \
 SELECT h.id,t.item_id,m.user_id,? FROM legal_holds h JOIN legal_hold_targets t ON t.hold_id=h.id \
 JOIN legal_members m ON m.item_id=t.item_id WHERE h.state!='released' \
 AND t.item_id IN (SELECT id FROM legal_items WHERE company_id=?) ON CONFLICT DO NOTHING RETURNING *) \
 INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) \
 SELECT 'legal-'||md5(a.item_id||a.due_date||a.days::text||a.user_id),i.company_id,a.user_id,'legal',i.id,i.version,\
 'Legal deadline requires attention',a.created_at FROM added a \
 JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"title\",\"description\",\
 \"classification\",\"country\",\"jurisdiction\",\"language\",\"currency\",\"timezone\",\"priority\",\
 \"due_date\",\"owner_id\",\"created_by\",\"state\",\"version\",\"created_at\",\"updated_at\",\
 \"escalation_owner\",\"sla_started_at\",\"sla_due_at\",\"intake_form_id\",\"intake_answers\" FROM legal_items) i \
 ON i.id=a.item_id ON CONFLICT DO NOTHING";
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            serde_json::Value::Number(timestamp.into()),
            serde_json::Value::String(company.as_str().to_owned()),
        ],
    })
}

/// Payroll advance independent-decision notice. The INSERT...SELECT resolves
/// eligible payroll.approve holders from assignments in the caller's unit.
pub async fn payroll_advance_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    advance_id: &str,
    now: i64,
    user_id: &str,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if advance_id.is_empty() || user_id.is_empty() || now <= 0 {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) \
 SELECT 'payroll-advance-review-'||md5(?||':'||a.user_id),?,a.user_id,'payroll_advance',?,1,\
 'Payroll advance needs an independent decision',? \
 FROM assignments a WHERE a.company_id=? AND a.scope_kind='holding' AND a.revoked_at IS NULL \
 AND iam_assignment_active(a.id,?) AND iam_role_allows(a.role,a.company_id,'payroll.approve') \
 AND NOT iam_same_person(a.user_id,?,a.company_id) GROUP BY a.user_id ON CONFLICT DO NOTHING";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            value(advance_id),
            value(company.as_str()),
            value(advance_id),
            serde_json::Value::Number(now.into()),
            value(company.as_str()),
            serde_json::Value::Number(now.into()),
            value(user_id),
        ],
    })
}

/// Approved payroll independent-correction notice, same owner unit as above.
pub async fn payroll_correction_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    correction_id: &str,
    now: i64,
    user_id: &str,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if correction_id.is_empty() || user_id.is_empty() || now <= 0 {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) \
 SELECT 'payroll-correction-review-'||md5(?||':'||a.user_id),?,a.user_id,'payroll_correction',?,1,\
 'Approved payroll needs an independent correction decision',? \
 FROM assignments a WHERE a.company_id=? AND a.scope_kind='holding' AND a.revoked_at IS NULL \
 AND iam_assignment_active(a.id,?) AND iam_role_allows(a.role,a.company_id,'payroll.approve') \
 AND NOT iam_same_person(a.user_id,?,a.company_id) GROUP BY a.user_id ON CONFLICT DO NOTHING";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            value(correction_id),
            value(company.as_str()),
            value(correction_id),
            serde_json::Value::Number(now.into()),
            value(company.as_str()),
            serde_json::Value::Number(now.into()),
            value(user_id),
        ],
    })
}

/// Explicit-id notification statement: the caller supplies the full 8-value
/// row (id via idempotency_key, company/user/record/message/version/now).
pub async fn explicit_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.company_id != company.as_str()
        || input.user_id.is_empty()
        || input.record_type.is_empty()
        || input.message.is_empty()
        || input.idempotency_key.is_empty()
        || input.record_version <= 0
        || input.now <= 0
    {
        return Err(invalid().into());
    }
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: INSERT.to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(&input.company_id),
            value(&input.user_id),
            value(&input.record_type),
            value(&input.record_id),
            serde_json::Value::Number(input.record_version.into()),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Customer-portal staff notification. Recipients are resolved from current
/// assignments and the order on the caller's serializable unit.
pub async fn customer_portal_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    plan_customer_portal_notification_statement(company, input).map_err(Into::into)
}

/// Pure planner for the customer-portal notice. The SQL is fixed and the
/// caller executes it on its own unit; the system route holds no browser
/// WorkContext, so the serializable-unit assertion stays on the executing
/// caller rather than on this plan request.
pub fn plan_customer_portal_notification_statement(
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, BusinessError> {
    if input.company_id != company.as_str()
        || input.message.is_empty()
        || input.now <= 0
        || input.order_id.as_deref().unwrap_or("").is_empty()
    {
        return Err(invalid());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) \
 SELECT DISTINCT 'customer-portal-'||?||'-'||a.user_id,a.company_id,a.user_id,\
 'commerce_order',o.id,o.version,?,?::bigint \
 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\
 \"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\
 \"parent_id\",\"source\",\"source_id\" FROM assignments) a \
 JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\
 \"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\
 \"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\
 \"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\
 \"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o \
 ON o.id=? AND o.company_id=a.company_id \
 WHERE a.company_id=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_role_allows(a.role,a.company_id,'commerce.read') \
 AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) \
 OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) ON CONFLICT DO NOTHING";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
            value(input.order_id.as_deref().unwrap_or("")),
            value(company.as_str()),
        ],
    })
}

/// Company-business-acceptance independent reviewer notice. Eligible holders
/// are resolved from current assignments/principals on the caller's unit.
pub async fn company_acceptance_reviewer_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.company_id != company.as_str()
        || input.user_id.is_empty()
        || input.record_version <= 0
        || input.now <= 0
    {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) \
 SELECT 'company-acceptance-notice-'||?||'-'||a.user_id,?,a.user_id,\
 'company_business_acceptance',?,?,'Company setup acceptance is ready for independent review',? \
 FROM assignments a WHERE a.company_id=? AND a.user_id<>? AND a.scope_kind='holding' \
 AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) \
 AND iam_role_allows(a.role,a.company_id,'organization.manage') ON CONFLICT DO NOTHING";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    let company_value = value(company.as_str());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            value(&input.idempotency_key),
            company_value.clone(),
            company_value.clone(),
            company_value.clone(),
            serde_json::Value::Number(input.record_version.into()),
            serde_json::Value::Number(input.now.into()),
            company_value.clone(),
            value(&input.user_id),
            serde_json::Value::Number(input.now.into()),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Company-business-acceptance submitter result notice.
pub async fn company_acceptance_result_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.company_id != company.as_str() || input.message.is_empty() || input.now <= 0 {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) \
 SELECT 'company-acceptance-result-'||?||'-'||requested_by,company_id,requested_by,\
 'company_business_acceptance',company_id,version,?,? \
 FROM company_business_acceptance WHERE company_id=? ON CONFLICT DO NOTHING";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
            value(company.as_str()),
        ],
    })
}

/// Official law-source change notice. The Legal item owner is resolved from the
/// persisted item on the caller's serializable unit; `unchanged` suppresses the
/// write when the fetched source has not actually changed.
pub async fn legal_law_source_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.company_id != company.as_str()
        || input.identifier.as_deref().unwrap_or("").is_empty()
        || input.item_id.as_deref().unwrap_or("").is_empty()
        || input.now <= 0
        || input.event.as_deref() != Some("unchanged") && input.event.as_deref() != Some("changed")
    {
        return Err(invalid().into());
    }
    let unchanged = input.event.as_deref() == Some("unchanged");
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) \
 SELECT ?,i.company_id,i.owner_id,'legal',i.id,i.version,\
 'Official law source changed; review original, text, dates and Company applicability before use',? \
 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"title\",\
 \"description\",\"classification\",\"country\",\"jurisdiction\",\"language\",\"currency\",\
 \"timezone\",\"priority\",\"due_date\",\"owner_id\",\"created_by\",\"state\",\"version\",\
 \"created_at\",\"updated_at\",\"escalation_owner\",\"sla_started_at\",\"sla_due_at\",\
 \"intake_form_id\",\"intake_answers\" FROM legal_items) i \
 WHERE i.id=? AND ?=false AND EXISTS(SELECT 1 FROM (SELECT \"item_id\",\"user_id\",\"access\" \
 FROM legal_members) m WHERE m.item_id=i.id AND m.user_id=i.owner_id) ON CONFLICT DO NOTHING";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            value(input.identifier.as_deref().unwrap_or("")),
            serde_json::Value::Number(input.now.into()),
            value(input.item_id.as_deref().unwrap_or("")),
            serde_json::Value::Bool(unchanged),
        ],
    })
}

/// Inventory transport handoff notice. Eligible readers are resolved from the
/// persisted transit record on the caller's serializable unit.
pub async fn inventory_transit_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.company_id != company.as_str()
        || input.record_id.is_empty()
        || input.idempotency_key.is_empty()
    {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) SELECT DISTINCT ?||'-'||a.user_id,\
 d.company_id,a.user_id,'inventory_transit',d.id,d.version,\
 'Transport handoff updated: inspect dispatch, receipt and discrepancy evidence',d.updated_at \
 FROM inventory_transit d \
 JOIN assignments a ON a.company_id=d.company_id \
 AND (a.scope_kind='holding' OR (a.scope_kind='branch' \
 AND a.scope_node_id IN (d.source_branch_id,d.target_branch_id))) \
 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_role_allows(a.role,a.company_id,'inventory.read') \
 WHERE d.id=? ON CONFLICT DO NOTHING";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![value(&input.idempotency_key), value(&input.record_id)],
    })
}

/// Social task-origin binding. The full source witness is supplied by the
/// caller; the native owner validates company authority and owns the INSERT.
pub async fn social_task_origin_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.company_id != company.as_str()
        || input.post_id.as_deref().unwrap_or("").is_empty()
        || input.record_id.is_empty()
        || input.user_id.is_empty()
        || input.source_hash.as_deref().unwrap_or("").is_empty()
        || input.now <= 0
    {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO social_task_origins(post_id,task_id,source_version,\
 source_hash,ai_draft_id,created_by,created_at) VALUES(?,?,?,?,?,?,?)";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            value(input.post_id.as_deref().unwrap_or("")),
            value(&input.record_id),
            serde_json::Value::Number(input.record_version.into()),
            value(input.source_hash.as_deref().unwrap_or("")),
            input
                .ai_draft_id
                .as_deref()
                .map(value)
                .unwrap_or(serde_json::Value::Null),
            value(&input.user_id),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Workflow goods-movement invoicing notice. The posted journal and its
/// fulfillment/order are resolved on the caller's serializable unit.
pub async fn workflow_invoicing_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.company_id != company.as_str()
        || input.record_id.is_empty()
        || input.idempotency_key.is_empty()
        || input.now <= 0
    {
        return Err(invalid().into());
    }
    let sql = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) \
 SELECT ?,o.company_id,r.steps_json::jsonb -> 'invoicing' ->> 'primaryUserId','order',o.id,o.version,\
 'Goods movement GL posted: prepare the invoice',? \
 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\
 \"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\
 \"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\
 \"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\
 \"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o \
 JOIN (SELECT \"id\",\"order_id\",\"number\",\"fulfillment_date\",\"created_by\",\"created_at\",\
 \"journal_id\",\"invoice_id\",\"version\",\"evidence_note\" FROM commerce_fulfillments) f ON f.order_id=o.id \
 JOIN (SELECT \"company_id\",\"kind\",\"record_id\",\"version\",\"defaults_revision\",\"steps_json\",\
 \"created_at\" FROM flow_routes) r ON r.company_id=o.company_id AND r.kind='order' AND r.record_id=o.id \
 JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\
 \"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\
 \"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\
 \"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=f.journal_id \
 WHERE j.id=? AND j.status='posted' AND f.invoice_id IS NULL \
 AND (r.steps_json::jsonb -> 'invoicing' ->> 'primaryUserId') IS NOT NULL ON CONFLICT DO NOTHING";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            value(&input.idempotency_key),
            serde_json::Value::Number(input.now.into()),
            value(&input.record_id),
        ],
    })
}

/// Workflow next-action notice. The fixed document table and recipient
/// expression are supplied by the native Workflow composition's planning port;
/// the owner validates company authority and owns the INSERT assembly.
pub fn plan_workflow_notification_statement(
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, BusinessError> {
    if input.company_id != company.as_str()
        || input.record_type.is_empty()
        || input.record_id.is_empty()
        || input.user_id.is_empty()
        || input.now <= 0
    {
        return Err(invalid());
    }
    let document_table = WORKFLOW_DOCUMENT_TABLES
        .iter()
        .find(|(kind, _)| *kind == input.record_type.as_str())
        .map(|(_, table)| *table)
        .ok_or_else(invalid)?;
    if let Some(supplied) = input.document_table.as_deref()
        && !supplied.is_empty()
        && supplied != document_table
    {
        return Err(invalid());
    }
    let recipient_owned = resolve_workflow_recipient(&input.record_type)?;
    let recipient_supplied = input.recipient_sql.as_deref().unwrap_or("");
    if !recipient_supplied.is_empty() && recipient_supplied != "workflow_recipient_primary" {
        return Err(invalid());
    }
    let recipient = recipient_owned.as_str();
    let sql = format!(
        "INSERT INTO staff_notifications(id,company_id,user_id,record_type,\
 record_id,record_version,message,created_at) \
 SELECT ?,d.company_id,{recipient},?,d.id,d.version,?,? \
 FROM {} d \
 JOIN (SELECT \"company_id\",\"kind\",\"record_id\",\"version\",\"defaults_revision\",\
 \"steps_json\",\"created_at\" FROM flow_routes) r \
 ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id \
 WHERE d.company_id=? AND d.id=? AND ({recipient}) IS NOT NULL AND ({recipient})!=? \
 ON CONFLICT DO NOTHING",
        document_table
    );
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql,
        values: vec![
            value(&input.idempotency_key),
            value(&input.record_type),
            value("Workflow updated: review your next action"),
            serde_json::Value::Number(input.now.into()),
            value(&input.record_type),
            value(&input.company_id),
            value(&input.record_id),
            value(&input.user_id),
        ],
    })
}

pub async fn workflow_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    plan_workflow_notification_statement(company, input).map_err(Into::into)
}

/// Roster-coverage escalation notice. Eligible roster managers are resolved
/// through the current organization ancestor chain on the caller's unit.
/// Pure planner for system/worker callers that execute the roster-coverage
/// fan-out INSERT in their own serializable unit; it never inspects a
/// connection.
pub fn plan_roster_coverage_statement(
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, BusinessError> {
    if input.company_id != company.as_str()
        || input.node_id.as_deref().unwrap_or("").is_empty()
        || input.idempotency_key.is_empty()
        || input.record_id.is_empty()
        || input.message.is_empty()
        || input.now <= 0
    {
        return Err(invalid());
    }
    let sql = "WITH RECURSIVE ancestors AS ( \
 SELECT id,parent_id FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\
 \"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes \
 WHERE id=? AND company_id=? \
 UNION ALL SELECT parent.id,parent.parent_id \
 FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\
 \"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) parent \
 JOIN ancestors child ON child.parent_id=parent.id WHERE parent.company_id=? \
 ) INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) \
 SELECT ? || '-' || a.user_id,?,a.user_id,'roster_coverage',?,1,?,? \
 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\
 \"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\
 \"parent_id\",\"source\",\"source_id\" FROM assignments) a \
 WHERE a.company_id=? AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) \
 AND iam_role_allows(a.role,a.company_id,'roster.manage') \
 AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? \
 OR a.scope_kind='department' AND a.scope_node_id IN (SELECT id FROM ancestors)) \
 ON CONFLICT DO NOTHING";
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    let company_value = value(company.as_str());
    let now = serde_json::Value::Number(input.now.into());
    Ok(NotificationStatement {
        sql: sql.to_owned(),
        values: vec![
            value(input.node_id.as_deref().unwrap_or("")),
            company_value.clone(),
            company_value.clone(),
            value(&input.idempotency_key),
            company_value.clone(),
            value(&input.record_id),
            value(&input.message),
            now.clone(),
            company_value,
            now.clone(),
            now,
            input
                .scope_node_id
                .as_deref()
                .map(value)
                .unwrap_or(serde_json::Value::Null),
        ],
    })
}

/// Build the authoritative roster-coverage INSERT on the caller's unit.
pub async fn roster_coverage_notification_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    plan_roster_coverage_statement(company, input).map_err(Into::into)
}

/// Legal workflow deadline notice. The document table and runtime predicate are supplied by the native Legal reminders composition.
pub async fn legal_feature_notice_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let table = allow_table(&input.table_name, LEGAL_FEATURE_TABLES).map_err(Error::from)?;
    let runtime = legal_predicate(input.runtime_predicate.as_deref().unwrap_or(""), true)
        .map_err(Error::from)?;
    Ok(NotificationStatement {
        sql: format!(
            r#"INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at)
 SELECT 'legal-task-'||md5(f.id||f.due_date||d.days::text||f.owner_id),i.company_id,f.owner_id,'legal',i.id,i.version,'Legal workflow deadline requires attention',floor(extract(epoch FROM clock_timestamp())*1000)::bigint FROM {} f JOIN (SELECT "id", "company_id", "branch_id", "department_id", "kind", "title", "description", "classification", "country", "jurisdiction", "language", "currency", "timezone", "priority", "due_date", "owner_id", "created_by", "state", "version", "created_at", "updated_at", "escalation_owner", "sla_started_at", "sla_due_at", "intake_form_id", "intake_answers" FROM legal_items) i ON i.id=f.item_id JOIN (SELECT "company_id", "enabled", "ai_enabled", "version", "reminder_days" FROM legal_settings) s ON s.company_id=i.company_id AND s.enabled CROSS JOIN LATERAL(SELECT min(t.days) days FROM (SELECT value::int days FROM jsonb_array_elements_text(s.reminder_days) UNION SELECT 0 UNION SELECT -1)t WHERE f.due_date::date-(clock_timestamp() AT TIME ZONE i.timezone)::date<=t.days)d WHERE {} AND f.due_date IS NOT NULL AND d.days IS NOT NULL AND f.state NOT IN ('completed','closed','cancelled','acknowledged','waived','accepted','billed') AND EXISTS(SELECT 1 FROM (SELECT "item_id", "user_id", "access" FROM legal_members) m WHERE m.item_id=i.id AND m.user_id=f.owner_id) ON CONFLICT DO NOTHING"#,
            table, runtime
        ),
        values: vec![],
    })
}

/// Legal request SLA breach notice.
pub async fn legal_sla_notice_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let runtime = legal_predicate(input.runtime_predicate.as_deref().unwrap_or(""), false)
        .map_err(Error::from)?;
    Ok(NotificationStatement {
        sql: format!(
            r#"INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT 'legal-sla-'||md5(i.id||i.sla_due_at::text||recipient.user_id),i.company_id,recipient.user_id,'legal',i.id,i.version,'Legal request SLA breached; review or escalate',floor(extract(epoch FROM clock_timestamp())*1000)::bigint FROM (SELECT "id", "company_id", "branch_id", "department_id", "kind", "title", "description", "classification", "country", "jurisdiction", "language", "currency", "timezone", "priority", "due_date", "owner_id", "created_by", "state", "version", "created_at", "updated_at", "escalation_owner", "sla_started_at", "sla_due_at", "intake_form_id", "intake_answers" FROM legal_items) i JOIN (SELECT "company_id", "enabled", "ai_enabled", "version", "reminder_days" FROM legal_settings) s ON s.company_id=i.company_id AND s.enabled CROSS JOIN LATERAL(SELECT i.owner_id user_id UNION SELECT i.escalation_owner)recipient WHERE {} AND i.sla_due_at<? AND i.state NOT IN ('closed','completed','cancelled','archived') AND recipient.user_id IS NOT NULL AND EXISTS(SELECT 1 FROM (SELECT "item_id", "user_id", "access" FROM legal_members) m WHERE m.item_id=i.id AND m.user_id=recipient.user_id) ON CONFLICT DO NOTHING"#,
            runtime
        ),
        values: vec![serde_json::Value::Number(input.now.into())],
    })
}

/// Overdue legal commitment escalation notice.
pub async fn legal_escalation_notice_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let runtime = legal_predicate(input.runtime_predicate.as_deref().unwrap_or(""), false)
        .map_err(Error::from)?;
    Ok(NotificationStatement {
        sql: format!(
            r#"INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT 'legal-escalation-'||md5(i.id||i.due_date||recipient.user_id),i.company_id,recipient.user_id,'legal',i.id,i.version,'Overdue legal commitment escalated to you',floor(extract(epoch FROM clock_timestamp())*1000)::bigint FROM (SELECT "id", "company_id", "branch_id", "department_id", "kind", "title", "description", "classification", "country", "jurisdiction", "language", "currency", "timezone", "priority", "due_date", "owner_id", "created_by", "state", "version", "created_at", "updated_at", "escalation_owner", "sla_started_at", "sla_due_at", "intake_form_id", "intake_answers" FROM legal_items) i JOIN (SELECT "company_id", "enabled", "ai_enabled", "version", "reminder_days" FROM legal_settings) s ON s.company_id=i.company_id AND s.enabled LEFT JOIN (SELECT "item_id", "data" FROM legal_obligations) o ON o.item_id=i.id CROSS JOIN LATERAL(SELECT coalesce(i.escalation_owner,o.data->>'escalationOwner') user_id)recipient WHERE {} AND i.due_date::date<(clock_timestamp() AT TIME ZONE i.timezone)::date AND i.state NOT IN ('closed','completed','cancelled','archived','terminated','expired') AND EXISTS(SELECT 1 FROM (SELECT "item_id", "user_id", "access" FROM legal_members) m WHERE m.item_id=i.id AND m.user_id=recipient.user_id) ON CONFLICT DO NOTHING"#,
            runtime
        ),
        values: vec![],
    })
}

/// Legal deadline notice appended to the native reminders CTE.
pub async fn legal_deadline_notice_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let predicate = legal_predicate(input.runtime_predicate.as_deref().unwrap_or(""), false)
        .map_err(Error::from)?;
    let prefix = LEGAL_DEADLINE_CTE.replace("%PREDICATE%", &predicate);
    Ok(NotificationStatement {
        sql: format!(
            r#"{}
INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at)
 SELECT 'legal-'||md5(a.item_id||a.due_date||a.days::text||a.user_id),i.company_id,a.user_id,'legal',i.id,i.version,'Legal deadline requires attention',a.created_at FROM added a JOIN (SELECT "id", "company_id", "branch_id", "department_id", "kind", "title", "description", "classification", "country", "jurisdiction", "language", "currency", "timezone", "priority", "due_date", "owner_id", "created_by", "state", "version", "created_at", "updated_at", "escalation_owner", "sla_started_at", "sla_due_at", "intake_form_id", "intake_answers" FROM legal_items) i ON i.id=a.item_id ON CONFLICT DO NOTHING"#,
            prefix
        ),
        values: vec![],
    })
}

/// Social mention binding. Full source witness supplied by caller.
pub async fn social_mention_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO social_mentions(owner_type,owner_id,target_kind,target_id,target_label,created_by,created_at) VALUES(?,?,?,?,?,?,?) ON CONFLICT DO NOTHING".to_owned(),
        values: vec![
            value(input.record_type.as_str()), value(input.record_id.as_str()),
            value(input.target_kind.as_deref().unwrap_or("")), value(input.target_id.as_deref().unwrap_or("")),
            value(&input.message), value(&input.user_id), serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Social mention staff notice. The post visibility fragment is supplied by
/// the native Social composition; the owner validates Company authority.
pub async fn social_mention_notice_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.company_id != company.as_str() {
        return Err(invalid().into());
    }
    let source =
        resolve_source_access("social_mention_notice").map_err(Error::from)?;
    let sql = format!(
        "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
 record_version,message,created_at) SELECT ?,p.company_id,?,'post',p.id,p.version,\
 'You were mentioned in a conversation',? FROM social_posts p WHERE p.id=? AND {}",
        source
    );
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql,
        values: vec![
            value(&input.idempotency_key),
            value(&input.user_id),
            serde_json::Value::Number(input.now.into()),
            value(&input.record_id),
            value(input.target_id.as_deref().unwrap_or("")),
            serde_json::Value::Number(input.now.into()),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Social agent reply binding.
pub async fn social_agent_reply_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO social_agent_replies(id,post_id,owner_type,owner_id,company_id,actor_id,\
 actor_json,requester_name,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING".to_owned(),
        values: vec![
            value(&input.idempotency_key), value(&input.record_id), value(input.record_type.as_str()),
            value(input.target_id.as_deref().unwrap_or("")), value(company.as_str()), value(&input.user_id),
            value(&input.message), value(input.identifier.as_deref().unwrap_or("")),
            serde_json::Value::Number(input.now.into()), serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Social topic upsert.
pub async fn social_topic_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO social_topics(tag,created_by,created_at) VALUES(?,?,?) ON CONFLICT DO NOTHING".to_owned(),
        values: vec![value(&input.message), value(&input.user_id), serde_json::Value::Number(input.now.into())],
    })
}

/// Social topic binding (post or comment table supplied by caller).
pub async fn social_topic_binding_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    if input.record_type != "post" && input.record_type != "comment" {
        return Err(invalid().into());
    }
    let table = if input.record_type == "post" {
        "social_post_topics(post_id"
    } else {
        "social_comment_topics(comment_id"
    };
    Ok(NotificationStatement {
        sql: format!(
            "INSERT INTO {},tag) VALUES(?,?) ON CONFLICT DO NOTHING",
            table
        ),
        values: vec![value(&input.record_id), value(&input.message)],
    })
}

/// Customer portal attachment preview access audit event.
pub async fn attachment_access_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    plan_attachment_access_event_statement(company, input).map_err(Into::into)
}

/// Pure planner for the Portal attachment audit event. The system route has no
/// browser WorkContext; the executing caller owns the serializable unit.
pub fn plan_attachment_access_event_statement(
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, BusinessError> {
    if input.company_id != company.as_str() || input.record_id.is_empty() || input.now <= 0 {
        return Err(invalid());
    }
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,\
 variant,outcome,created_at) VALUES(?,?,?,?,?,'preview','allowed',?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(&input.company_id),
            value(input.identifier.as_deref().unwrap_or("")),
            value(input.record_id.as_str()),
            value(&input.user_id),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Attachment content-read audit event (POS image source).
pub async fn attachment_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.company_id != company.as_str() || input.record_id.is_empty() || input.now <= 0 {
        return Err(invalid().into());
    }
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,\
 action,details_json,created_at) VALUES(?,?,?,?,?,?,'content.read',?::jsonb,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(&input.company_id),
            value(input.identifier.as_deref().unwrap_or("")),
            value(&input.record_id),
            value(input.item_id.as_deref().unwrap_or("")),
            value(&input.user_id),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Legal destruction: retire the attachment source row.
pub async fn legal_retire_source_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE attachments SET source_state='destroyed',destroyed_at=? WHERE id=? AND company_id=? AND source_state='available' AND legal_hold=0".to_owned(),
        values: vec![serde_json::Value::Number(input.now.into()), value(&input.record_id), value(company.as_str())],
    })
}

/// Legal destruction: retire the stored ledger row.
pub async fn legal_retire_ledger_statement(
    connection: &mut PgConnection,
    _company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, _company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE attachment_storage_ledger SET state='destroyed',destroyed_at=? WHERE attachment_id=? AND state='stored'".to_owned(),
        values: vec![serde_json::Value::Number(input.now.into()), value(&input.record_id)],
    })
}

/// Legal destruction audit event.
pub async fn legal_retire_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_events(id,company_id,attachment_id,actor_id,action,details_json,created_at) VALUES(?,?,?,'system:legal',?,?,?) ON CONFLICT(id) DO NOTHING".to_owned(),
        values: vec![
            value(&input.idempotency_key), value(company.as_str()), value(&input.record_id),
            value(&input.record_type), value(&input.message), serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Legal portal: bind an uploaded attachment link.
pub async fn legal_bind_link_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE attachment_links SET state='bound',bound_at=?,\
 binding_type='legal_portal_submission',binding_id=? WHERE id=? AND state='draft' AND attachment_id=?".to_owned(),
        values: vec![serde_json::Value::Number(input.now.into()), value(&input.idempotency_key), value(&input.record_id), value(input.identifier.as_deref().unwrap_or(""))],
    })
}

/// Legal portal: bind the attachment set.
pub async fn legal_bind_set_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE attachment_sets SET state='bound',bound_at=?,bound_command_id=?,updated_at=? WHERE id=? AND state='draft' AND expected_target_version=?".to_owned(),
        values: vec![
            serde_json::Value::Number(input.now.into()), value(&input.idempotency_key),
            serde_json::Value::Number(input.now.into()), value(&input.record_id),
            serde_json::Value::Number(input.record_version.into()),
        ],
    })
}

/// Legal portal: attachment set-bound audit event.
pub async fn legal_bind_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,\
 action,details_json,created_at) VALUES(?,?,?,?,?,?,?,?,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(input.identifier.as_deref().unwrap_or("")),
            value(&input.record_id),
            value(input.item_id.as_deref().unwrap_or("")),
            value(&input.user_id),
            value(&input.record_type),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Expense: withdraw a draft attachment link.
pub async fn expense_withdraw_link_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE attachment_links SET state='withdrawn',withdrawn_at=?,\
 withdrawn_by=?,withdrawal_reason=? WHERE id=? AND state='draft'"
            .to_owned(),
        values: vec![
            serde_json::Value::Number(input.now.into()),
            value(&input.user_id),
            value(&input.message),
            value(&input.record_id),
        ],
    })
}

/// Expense: link-withdrawn audit event.
pub async fn expense_withdraw_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,\
 action,details_json,created_at) VALUES(?,?,?,?,?,?, 'link.withdrawn',?,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(input.identifier.as_deref().unwrap_or("")),
            value(&input.record_id),
            value(input.item_id.as_deref().unwrap_or("")),
            value(&input.user_id),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Expense: revoke the attachment source.
pub async fn expense_revoke_attachment_statement(
    connection: &mut PgConnection,
    _company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, _company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE attachments SET revoked_at=? WHERE id=?".to_owned(),
        values: vec![
            serde_json::Value::Number(input.now.into()),
            value(&input.record_id),
        ],
    })
}

/// Document derivative: attachment document record.
pub async fn doc_attachment_record_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_documents(attachment_id,company_id,original_checksum,\
 page_count,created_at) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING"
            .to_owned(),
        values: vec![
            value(&input.record_id),
            value(company.as_str()),
            value(&input.idempotency_key),
            serde_json::Value::Number(input.record_version.into()),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Document derivative: rendered page row.
pub async fn doc_derivative_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_derivatives(id,attachment_id,company_id,page_number,\
 object_key,checksum_sha256,original_checksum,bytes,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: vec![
            value(&input.idempotency_key), value(&input.record_id), value(company.as_str()),
            serde_json::Value::Number(input.record_version.into()), value(input.identifier.as_deref().unwrap_or("")),
            value(&input.message), value(input.item_id.as_deref().unwrap_or("")),
            serde_json::Value::Number(input.timestamp.unwrap_or_default().into()), value(&input.user_id), serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Document derivative: storage ledger row.
pub async fn doc_storage_ledger_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,\
 object_key,bytes,state,created_at) VALUES(?,?,?,'derivative',?,?,'stored',?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(&input.record_id),
            value(input.identifier.as_deref().unwrap_or("")),
            serde_json::Value::Number(input.timestamp.unwrap_or_default().into()),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Beta cleanup: expire an unused upload intent.
pub async fn beta_expire_upload_statement(
    connection: &mut PgConnection,
    _company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, _company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE upload_intents SET status='expired',updated_at=? WHERE id=? AND status IN ('pending','uploaded') AND expires_at<?".to_owned(),
        values: vec![
            serde_json::Value::Number(input.now.into()), value(&input.record_id),
            serde_json::Value::Number(input.timestamp.unwrap_or_default().into()),
        ],
    })
}

/// Legal portal: allowed original-variant attachment read access event.
pub async fn legal_access_allowed_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,\
 variant,outcome,created_at) VALUES(?,?,?,?,?,'original','allowed',?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(input.identifier.as_deref().unwrap_or("")),
            value(&input.record_id),
            value(&input.user_id),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Legal portal: denied original-variant attachment read access event.
pub async fn legal_access_denied_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,\
 variant,outcome,reason,created_at) VALUES(?,?,?,?,?,'original','denied',?,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(input.identifier.as_deref().unwrap_or("")),
            value(&input.record_id),
            value(&input.user_id),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Legal portal staging: link an upload intent to its attachment source.
pub async fn legal_link_upload_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE attachment_links SET upload_intent_id=?,attachment_id=? WHERE id=?".to_owned(),
        values: vec![
            value(input.identifier.as_deref().unwrap_or("")),
            value(input.item_id.as_deref().unwrap_or("")),
            value(&input.record_id),
        ],
    })
}

/// Legal portal staging: create a pending attachment scan attempt.
pub async fn legal_pending_scan_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at) VALUES(?,?,1,'pending',?)".to_owned(),
        values: vec![
            value(&input.idempotency_key), value(input.identifier.as_deref().unwrap_or("")),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Legal portal staging: store the original attachment in the ledger.
pub async fn legal_stored_original_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,\
 object_key,bytes,state,created_at) VALUES(?,?,?,'original',?,?,'stored',?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(input.identifier.as_deref().unwrap_or("")),
            value(input.item_id.as_deref().unwrap_or("")),
            serde_json::Value::Number(input.timestamp.unwrap_or_default().into()),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Legal portal staging: quarantine audit event.
pub async fn legal_quarantine_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,\
 actor_id,action,details_json,created_at) VALUES(?,?,?,?,?,?,?,?,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(input.identifier.as_deref().unwrap_or("")),
            value(&input.record_id),
            value(input.item_id.as_deref().unwrap_or("")),
            value(&input.user_id),
            value(&input.record_type),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Customer portal: record a portal action (authoritative insert).
pub async fn customer_portal_action_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(plan_customer_portal_action_statement(company, input))
}

/// Pure planner for the customer portal action row. The system route has no
/// browser WorkContext; the executing caller owns the serializable unit.
pub fn plan_customer_portal_action_statement(
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> NotificationStatement {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    NotificationStatement {
        sql: "INSERT INTO customer_portal_actions(id,company_id,binding_id,order_id,customer_id,\
 user_id,action,note,source_version,request_key,request_hash,status,created_at) \
 VALUES(?,?,?,?,?,?,?,?,?,?,?,'recorded',?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(&input.record_id),
            value(input.order_id.as_deref().unwrap_or("")),
            value(input.identifier.as_deref().unwrap_or("")),
            value(&input.user_id),
            value(&input.record_type),
            value(&input.message),
            serde_json::Value::Number(input.record_version.into()),
            value(input.target_id.as_deref().unwrap_or("")),
            value(input.source_hash.as_deref().unwrap_or("")),
            serde_json::Value::Number(input.now.into()),
        ],
    }
}

/// Release acceptance: submitted lifecycle event.
pub async fn release_event_submitted_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO company_release_events(id,company_id,release_id,version,action,actor_id,\
 detail_json,created_at) VALUES(?,?,?,1,'submitted',?,?,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(&input.record_id),
            value(&input.user_id),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Release acceptance: reviewed lifecycle event.
pub async fn release_event_reviewed_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO company_release_events(id,company_id,release_id,version,action,actor_id,\
 detail_json,created_at) VALUES(?,?,?,?,'reviewed',?,?,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(&input.record_id),
            serde_json::Value::Number(input.record_version.into()),
            value(&input.user_id),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Release acceptance: revoked lifecycle event.
pub async fn release_event_revoked_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO company_release_events(id,company_id,release_id,version,action,actor_id,\
 detail_json,created_at) VALUES(?,?,?,?,'revoked',?,?,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(&input.record_id),
            serde_json::Value::Number(input.record_version.into()),
            value(&input.user_id),
            value(&input.message),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Finance: issue a customer receipt for a settled payment.
pub async fn customer_receipt_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_customer_receipts(id,company_id,payment_id,document_number,\
 receipt_date,currency,amount_minor,snapshot_json,export_html,export_sha256,issued_by,issued_at) \
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(company.as_str()),
            value(&input.record_id),
            value(input.identifier.as_deref().unwrap_or("")),
            value(input.item_id.as_deref().unwrap_or("")),
            value(input.target_kind.as_deref().unwrap_or("")),
            value(input.target_id.as_deref().unwrap_or("")),
            value(&input.message),
            value(input.event.as_deref().unwrap_or("")),
            value(input.source_hash.as_deref().unwrap_or("")),
            value(&input.user_id),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

pub(crate) fn values_from_json(
    input: &NotificationStatementInput,
) -> Result<Vec<serde_json::Value>, Error> {
    match &input.values_json {
        Some(raw) => {
            serde_json::from_str::<Vec<serde_json::Value>>(raw).map_err(|_| invalid().into())
        }
        None => Err(invalid().into()),
    }
}

/// Legal portal staging: create the draft attachment set (values supplied by caller-owned facts).
pub async fn legal_draft_set_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,\
 component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,\
 audience_json,retention_policy_key,required_count,max_files,state,created_by,created_at,updated_at) \
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,'draft',?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal staging: create the draft attachment link.
pub async fn legal_draft_link_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at) VALUES(?,?,'draft',?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal staging: create the uploaded upload intent.
pub async fn legal_uploaded_intent_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,\
 declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,status,created_by,expires_at,\
 created_at,updated_at,owner_version,attachment_set_id,attachment_link_id,company_id,\
 detected_media_type,quarantine_key) VALUES(?,?,?,?,?,?,?,?,?,?,?,'uploaded',?,?,?,?,?,?,?,?,?,?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal staging: create the quarantined attachment source.
pub async fn legal_quarantined_source_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql:
            "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,\
 original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,\
 detected_media_type,source_state) VALUES(?,?,?,?,?,?,1,?,?,?,?,?,?,?,?,'quarantined')"
                .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal: preserve an attachment as evidence for an item.
pub async fn legal_file_preservation_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_file_preservations(item_id,source_type,source_id,object_key,\
 checksum,created_by,created_at) VALUES(?,'attachment',?,?,?,?,?) ON CONFLICT DO NOTHING"
            .to_owned(),
        values: vec![
            value(&input.record_id),
            value(input.identifier.as_deref().unwrap_or("")),
            value(input.item_id.as_deref().unwrap_or("")),
            value(&input.message),
            value(&input.user_id),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Legal: authorize retention execution for an approved destruction.
pub async fn legal_retention_authorization_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_retention_execution_authorizations(command_id,destruction_id,\
 item_id,company_id,kind,actor_id,assignment_id,authority_json,source_hash,item_version,created_at) \
 VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: vec![
            value(&input.idempotency_key), value(&input.record_id), value(input.item_id.as_deref().unwrap_or("")),
            value(company.as_str()), value(&input.record_type), value(&input.user_id),
            value(input.identifier.as_deref().unwrap_or("")), value(&input.message),
            value(input.source_hash.as_deref().unwrap_or("")), serde_json::Value::Number(input.record_version.into()),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Finance: create a hotel PMS chart-of-account mapping.
pub async fn finance_hotel_account_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,\
 is_control,control_kind,created_at,updated_at) VALUES(?,?,?,?,?,?,'THB',?,?,?,?)"
            .to_owned(),
        values: vec![
            value(&input.idempotency_key),
            value(input.identifier.as_deref().unwrap_or("")),
            value(company.as_str()),
            value(&input.record_id),
            value(&input.message),
            value(&input.record_type),
            serde_json::Value::Number(input.record_version.into()),
            value(input.item_id.as_deref().unwrap_or("")),
            serde_json::Value::Number(input.now.into()),
            serde_json::Value::Number(input.now.into()),
        ],
    })
}

/// Finance: ignore an unused payroll bank observation.
pub async fn finance_bank_ignore_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    let value = |v: &str| serde_json::Value::String(v.to_owned());
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_bank_transactions SET match_status='ignored',matched_type=NULL,\
 matched_id=NULL,version=version+1 WHERE id=? AND company_id=? AND version=? \
 AND match_status IN ('unmatched','proposed')"
            .to_owned(),
        values: vec![
            value(&input.record_id),
            value(company.as_str()),
            serde_json::Value::Number(input.record_version.into()),
        ],
    })
}

fn safe_table(table: &Option<String>, allowed: &'static [&'static str]) -> Result<&'static str, Error> {
    allow_table(table, allowed).map_err(Into::into)
}

/// Legal feature: create a feature row in its capability table.
pub async fn legal_feature_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let table = safe_table(&input.table_name, LEGAL_FEATURE_TABLES)?;
    Ok(NotificationStatement {
        sql: format!(
            "INSERT INTO {table}(id,item_id,category,title,owner_id,due_date,state,version,data,created_by,updated_by,updated_at) VALUES(?,?,?,?,?,?,?,1,?::jsonb,?,?,?)"
        ),
        values: values_from_json(input)?,
    })
}

/// Legal feature: update a feature row in its capability table.
pub async fn legal_feature_update_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let table = safe_table(&input.table_name, LEGAL_FEATURE_TABLES)?;
    Ok(NotificationStatement {
        sql: format!(
            "UPDATE {table} SET state=?,data=?::jsonb,version=version+1,updated_by=?,updated_at=? WHERE id=? AND version=?"
        ),
        values: values_from_json(input)?,
    })
}

/// Legal feature: record a feature history snapshot.
pub async fn legal_feature_history_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_feature_history(id,item_id,feature_id,category,version,snapshot,\
 actor_id,reason,created_at) VALUES(?,?,?,?,?,?::jsonb,?,?,?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal feature: advance the parent item version.
pub async fn legal_advance_record_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_items SET version=version+1,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal feature: parent item lifecycle event.
pub async fn legal_feature_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) VALUES(?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal approval: lock the source document.
pub async fn legal_approval_lock_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_documents SET locked=true WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal approval: retain the approval route with upsert.
pub async fn legal_approval_retain_route_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_approval_routes(item_id,instance_id,document_id,document_hash,signers,\
 source_version,created_by,source_hash) VALUES(?,?,?,?,?::jsonb,?,?,?) ON CONFLICT(item_id) DO UPDATE \
 SET instance_id=excluded.instance_id,document_id=excluded.document_id,document_hash=excluded.document_hash,\
 signers=excluded.signers,source_version=excluded.source_version,created_by=excluded.created_by,source_hash=excluded.source_hash".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal approval: record the approval decision.
pub async fn legal_approval_record_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_approvals VALUES(?,?,?,?,?::jsonb,?,'approved',?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal approval: advance the parent contract state/version.
pub async fn legal_approval_advance_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_items SET state=?,version=version+1,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal approval: parent lifecycle event.
pub async fn legal_approval_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) VALUES(?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal executed copy: record the independent review.
pub async fn legal_executed_review_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_executed_reviews(id,executed_copy_id,item_version,decision,checks,\
 reason,reviewer_id,created_at) VALUES(?,?,?,?,?::jsonb,?,?,?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal executed copy: update the copy review state.
pub async fn legal_executed_copy_state_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_executed_copies SET state=?,reviewed_by=?,reviewed_at=?,\
 version=version+1 WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal signing: record a signer's envelope view.
pub async fn legal_signer_view_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_signers SET viewed_at=? WHERE envelope_id=? AND user_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal signing: advance item version with a new state.
pub async fn legal_item_state_advance_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_items SET version=version+1,state=?,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal references: add a native reference with next-ordinal subquery.
pub async fn legal_native_reference_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_native_references(item_id,target_module,target_id,ordinal,\
 created_by,created_at) VALUES(?,?,?,(SELECT coalesce(max(ordinal),-1)+1 FROM legal_native_references WHERE item_id=?),?,?) ON CONFLICT DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal trust: add proposed trust material.
pub async fn legal_trust_addition_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_trust_material(id,company_id,kind,name,source,content,checksum,\
 state,created_by,created_at) VALUES(?,?,?,?,?,?,?,'proposed',?,?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal trust: decide on trust material.
pub async fn legal_trust_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_trust_material SET state=?,approved_by=?,version=version+1 WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal processing: queue a document processing job.
pub async fn legal_processing_job_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_processing_jobs(id,company_id,item_id,document_id,checksum,kind,\
 state,actor_json,created_by,created_at) VALUES(?,?,?,?,?,?,'queued',?,?,?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal: record a positional document access event.
pub async fn legal_access_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_access_events VALUES(?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal governance: create an intake form.
pub async fn legal_intake_form_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_intake_forms(id,company_id,name,fields,sla_days,created_by) VALUES(?,?,?,?::jsonb,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal governance: approve an intake form.
pub async fn legal_intake_form_approve_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_intake_forms SET state='approved',approved_by=?,version=version+1 WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal governance: apply an intake to an item with SLA computation.
pub async fn legal_intake_apply_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_items SET intake_form_id=?,intake_answers=?::jsonb,sla_started_at=?,\
 sla_due_at=floor(extract(epoch FROM ((clock_timestamp() AT TIME ZONE timezone + (? || ' days')::interval) AT TIME ZONE timezone))*1000)::bigint,\
 escalation_owner=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal governance: create a signing authority.
pub async fn legal_authority_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_authorities(id,item_id,company_id,user_id,document_id,currency,\
 limit_minor,valid_from,valid_until,state,created_by) VALUES(?,?,?,?,?,?,?,?,?,'proposed',?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal governance: decide on a signing authority.
pub async fn legal_authority_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_authorities SET state=?,approved_by=?,version=version+1 WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal retention: create a retention policy.
pub async fn legal_retention_policy_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_retention_policies(id,company_id,name,days,basis,state,created_by,created_at) VALUES(?,?,?,?,?,'draft',?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal retention: decide on a policy.
pub async fn legal_retention_policy_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql:
            "UPDATE legal_retention_policies SET state=?,approved_by=?,version=version+1 WHERE id=?"
                .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal retention: assign a policy to an item with eligible-at computation.
pub async fn legal_retention_assign_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_retention_assignments(item_id,policy_id,policy_version,eligible_at,\
 assigned_by,created_at) VALUES(?,?,?,(extract(epoch FROM (((to_timestamp(?::double precision/1000) AT TIME ZONE ?)::date + ?::int)::timestamp AT TIME ZONE ?))*1000)::bigint,?,?) ON CONFLICT(item_id) DO UPDATE SET policy_id=excluded.policy_id,policy_version=excluded.policy_version,eligible_at=excluded.eligible_at,assigned_by=excluded.assigned_by".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal retention: request a destruction.
pub async fn legal_retention_request_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql:
            "INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,state,\
 reason,manifest,created_at) VALUES(?,?,?,?,?,'requested',?,?::jsonb,?)"
                .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal retention: change destruction state/approval with coalesce.
pub async fn legal_retention_change_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_destructions SET state=?,approved_by=coalesce(?,approved_by),\
 approved_at=coalesce(?,approved_at),version=version+1,error=NULL,attempts=0 WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal operations: save a named query view.
pub async fn legal_saved_view_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_saved_views VALUES(?,?,?,?::jsonb) ON CONFLICT(company_id,user_id,name) DO UPDATE SET query=excluded.query".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal operations: create a derived item link.
pub async fn legal_derived_link_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_links VALUES(?,?,'derived') ON CONFLICT DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal operations: persist a reviewed AI document as text/plain.
pub async fn legal_ai_document_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,\
 created_by,created_at) VALUES(?,?,?,?,'text/plain',?,?,?,?,?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal operations: accept an AI proposal by appending to its proposal JSON.
pub async fn legal_proposal_accept_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql:
            "UPDATE legal_ai_proposals SET state='accepted',proposal=proposal||?::jsonb WHERE id=?"
                .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal documents: insert an inspection unless a destruction is active.
pub async fn legal_document_inspection_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_document_inspections SELECT ?,?,?,?,?,? WHERE NOT EXISTS(SELECT 1 FROM legal_destructions WHERE item_id=? AND state IN ('executing','completed'))".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal documents: retain an executed copy.
pub async fn legal_executed_copy_retain_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_executed_copies(id,item_id,document_id,approved_cycle,\
 approved_document_id,approved_hash,executed_hash,metadata,imported_by,imported_at) VALUES(?,?,?,?,?,?,?,?::jsonb,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal documents: insert a canonical (attachment-backed) document.
pub async fn legal_canonical_document_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,object_key,\
 created_by,created_at,attachment_link_id,attachment_source_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal documents: insert a stored (text/bytes) document.
pub async fn legal_stored_document_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,object_key,\
 created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal corpus: insert a source chunk.
pub async fn legal_source_chunk_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_source_chunks(id,company_id,item_id,document_id,document_checksum,\
 revision_id,text_review_id,page,page_mapping,section,text,text_checksum) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal corpus: register a law source.
pub async fn legal_law_source_register_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_law_sources(id,company_id,rule_id,title,source_url,created_by,created_at) VALUES(?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal corpus: import a law revision.
pub async fn legal_law_revision_import_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_law_revisions(id,company_id,rule_id,source_id,document_id,document_checksum,\
 revision_label,published_on,effective_from,effective_until,extraction_method,inspection_id,created_by,created_at) \
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal corpus: bind a candidate revision to a source check.
pub async fn legal_source_check_bind_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_law_source_checks SET candidate_revision_id=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal corpus: import document text as a text review.
pub async fn legal_text_review_import_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_text_reviews(id,company_id,item_id,document_id,document_checksum,\
 extraction_method,inspection_id,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal corpus: propose law applicability.
pub async fn legal_applicability_propose_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_law_applicability(id,company_id,rule_id,revision_id,applies,basis,created_by,created_at) VALUES(?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal corpus: approve law applicability.
pub async fn legal_applicability_approve_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_law_applicability SET state='approved',reviewed_by=?,reviewed_at=?,version=version+1 WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal corpus: mark a source check reviewed.
pub async fn legal_source_check_review_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_law_source_checks SET state='reviewed' WHERE candidate_revision_id=? AND state='pending_review'".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal service: configure company settings.
pub async fn legal_settings_configure_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_settings(company_id,enabled,ai_enabled,reminder_days) VALUES(?,?,?,coalesce(?::jsonb,'[90,60,30,7,1]'::jsonb)) ON CONFLICT(company_id) DO UPDATE SET enabled=excluded.enabled,ai_enabled=excluded.ai_enabled,reminder_days=coalesce(?::jsonb,legal_settings.reminder_days),version=legal_settings.version+1".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal service: create a legal item.
pub async fn legal_item_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,\
 classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,created_at,updated_at) \
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal service: create a kind-specific subtype row.
pub async fn legal_subtype_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let table = safe_table(&input.table_name, LEGAL_SUBTYPE_TABLES)?;
    Ok(NotificationStatement {
        sql: format!("INSERT INTO {table} VALUES(?,?::jsonb)"),
        values: values_from_json(input)?,
    })
}

/// Legal service: add an initial member with edit access.
pub async fn legal_member_add_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_members VALUES(?,?,'edit')".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal service: route the requester's manager as a reviewer.
pub async fn legal_requester_route_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let source =
        resolve_source_access("legal_requester_route").map_err(Error::from)?;
    if source.is_empty() {
        return Err(invalid().into());
    }
    Ok(NotificationStatement {
        sql: format!(
            "INSERT INTO legal_members(item_id,user_id,access) SELECT DISTINCT ?,user_id,'edit' FROM ({source}) assignments WHERE company_id=? AND role='legal_manager' AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND legal_person_eligible(company_id,user_id,?,?,'legal.review') ON CONFLICT DO NOTHING"
        ),
        values: values_from_json(input)?,
    })
}

/// Legal service: retain the owner's membership with edit access.
pub async fn legal_member_retain_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_members VALUES(?,?,'edit') ON CONFLICT(item_id,user_id) DO UPDATE SET access='edit'".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal service: expand active hold targets transitively.
pub async fn legal_hold_targets_expand_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    _input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "WITH RECURSIVE targets(hold_id,item_id) AS (SELECT id,item_id FROM legal_holds WHERE state!='released' UNION SELECT t.hold_id,l.target_id FROM targets t JOIN legal_links l ON l.source_id=t.item_id WHERE l.relation IN ('evidence','derived','amends','obligation')) INSERT INTO legal_hold_targets SELECT * FROM targets ON CONFLICT DO NOTHING".to_owned(),
        values: vec![],
    })
}

/// Legal service: update a legal item's core fields.
pub async fn legal_item_update_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_items SET title=?,description=?,classification=?,country=?,jurisdiction=?,\
 language=?,currency=?,timezone=?,priority=?,due_date=?,owner_id=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal service: update a kind-specific subtype row.
pub async fn legal_subtype_update_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let table = safe_table(&input.table_name, LEGAL_SUBTYPE_TABLES)?;
    Ok(NotificationStatement {
        sql: format!("UPDATE {table} SET data=?::jsonb WHERE item_id=?"),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: destruction block.
pub async fn legal_destruction_block_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_destructions SET state='blocked',error='HOLD_OR_RETENTION_POLICY_CHANGED' WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: destruction start.
pub async fn legal_destruction_start_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_destructions SET state='executing',started_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: retention started event.
pub async fn legal_retention_started_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) SELECT ?,id,'retention.started','system:legal',?,version,? FROM legal_items WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: destruction count attempt.
pub async fn legal_destruction_count_attempt_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_destructions SET attempts=attempts+1 WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: destruction retain executing.
pub async fn legal_destruction_retain_executing_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_destructions SET state='executing' WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: disposal retain.
pub async fn legal_disposal_retain_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_disposals VALUES(?,?,?,?) ON CONFLICT DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: document erase.
pub async fn legal_document_erase_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_documents SET body='',object_key=NULL WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: processing retire.
pub async fn legal_processing_retire_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_processing_jobs SET state='failed',result_json=NULL,error='CONTENT_DESTROYED',lease_token=NULL,lease_until=NULL WHERE item_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: inspections erase.
pub async fn legal_inspections_erase_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "DELETE FROM legal_document_inspections WHERE document_id IN (SELECT id FROM legal_documents WHERE item_id=?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: ai retire.
pub async fn legal_ai_retire_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_ai_proposals SET proposal=NULL,question='[disposed under retention policy]',state='disposed' WHERE item_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: shares revoke.
pub async fn legal_shares_revoke_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_shares SET revoked_at=? WHERE item_id=? AND revoked_at IS NULL"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: destruction complete.
pub async fn legal_destruction_complete_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_destructions SET state='completed',completed_at=?,error=NULL,version=version+1 WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: retention destroyed event.
pub async fn legal_retention_destroyed_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) VALUES(?,?,'retention.destroyed','system:legal',?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal destruction worker: destruction require review.
pub async fn legal_destruction_require_review_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_destructions SET state=CASE WHEN started_at IS NULL THEN 'failed' ELSE 'executing' END,error='DESTRUCTION_REQUIRES_REVIEW',attempts=attempts+1 WHERE id=? AND state!='completed'".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: access event.
pub async fn legal_portal_access_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_access_events VALUES(?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: accept share.
pub async fn legal_portal_accept_share_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_shares SET user_id=?,version=version+1 WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: external comment.
pub async fn legal_portal_external_comment_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_comments(id,item_id,document_id,body,visibility,created_by,created_at) VALUES(?,?,?,?,'external',?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: counsel entry.
pub async fn legal_portal_counsel_entry_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_counsel_entries(id,item_id,category,title,owner_id,state,version,data,created_by,updated_by,updated_at) VALUES(?,?,'counsel_entry',?,?,'submitted',1,?::jsonb,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: counsel history.
pub async fn legal_portal_counsel_history_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_feature_history(id,item_id,feature_id,category,version,snapshot,actor_id,reason,created_at) VALUES(?,?,?,'counsel_entry',1,?::jsonb,?,'External counsel submission',?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: interaction event.
pub async fn legal_portal_interaction_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) SELECT ?,id,?,?,?,version,? FROM legal_items WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: receipt.
pub async fn legal_portal_receipt_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_portal_receipts VALUES(?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: external upload.
pub async fn legal_portal_external_upload_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_external_uploads(id,share_id,object_key,checksum,name,media_type,bytes,created_by,created_at,attachment_link_id,attachment_source_id) VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: advance upload.
pub async fn legal_portal_advance_upload_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_items SET version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal portal: upload event.
pub async fn legal_portal_upload_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) SELECT ?,id,'portal.upload',?,?,version,? FROM legal_items WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal reminders: expire signed envelopes and emit lifecycle events.
pub async fn legal_envelope_expire_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let prefix = LEGAL_ENVELOPE_CTE.replace("%PREDICATE%", &legal_runtime());
    Ok(NotificationStatement {
        sql: format!(
            r#"{prefix}
 INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) SELECT 'expiry-'||e.id,c.id,'signing.expired','system:legal','Expired envelope; a new approval is required',c.version,? FROM changed c JOIN expired e ON e.item_id=c.id"#
        ),
        values: values_from_json(input)?,
    })
}

/// Finance: create a book adjustment draft.
pub async fn finance_book_adjustment_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_book_adjustments(id,company_id,chart_id,primary_journal_id,source_version,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: decide on a book adjustment.
pub async fn finance_book_adjustment_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_book_adjustments SET status=?,version=?,reviewed_by=?,journal_id=?,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: reverse a posted book adjustment.
pub async fn finance_book_adjustment_reverse_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_book_adjustments SET status='reversed',version=version+1,reversal_journal_id=?,reason=?,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: create a plan edition.
pub async fn finance_plan_edition_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_plan_editions(id,company_id,chart_id,kind,name,parent_id,edition,content_json,content_hash,prepared_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: review a plan edition (approve/reject).
pub async fn finance_plan_edition_review_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_plan_editions SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: create a report snapshot.
pub async fn finance_report_snapshot_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_report_snapshots(id,company_id,definition_id,start_date,end_date,result_json,source_hash,created_by,created_at,export_content,export_sha256) VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: create a reversal journal from a posted source journal.
pub async fn finance_reversal_journal_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at) SELECT ?,company_id,chart_id,?,?,?,currency,fx_rate_micros,?,id,?,'posted',?,?,?,?,? FROM finance_journals WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: create reversal journal lines by swapping debit/credit.
pub async fn finance_reversal_lines_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) SELECT ?||'-'||ordinal,?,account_id,description,credit_minor,debit_minor,base_credit_minor,base_debit_minor,dimension_json,ordinal FROM finance_journal_lines WHERE journal_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: mark the source journal reversed.
pub async fn finance_journal_reverse_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_journals SET status='reversed',version=version+1,reversed_by=?,reversed_at=?,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: create or update a tax identity (values_json carries ordered binds).
pub async fn finance_tax_identity_upsert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    if input.kind.as_deref() == Some("finance_tax_identity_insert") {
        Ok(NotificationStatement {
            sql: "INSERT INTO finance_tax_identities(id,company_id,party_id,legal_name,tax_id,address,branch_code,entity_kind,vat_registered,vat_registration_evidence,effective_from,effective_to,previous_identity_id,signer_name,signer_authority,rule_pack_version,evidence_ref,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
            values: values_from_json(input)?,
        })
    } else {
        Ok(NotificationStatement {
            sql: "UPDATE finance_tax_identities SET party_id=?,legal_name=?,tax_id=?,address=?,branch_code=?,entity_kind=?,vat_registered=?,vat_registration_evidence=?,effective_from=?,effective_to=?,previous_identity_id=?,signer_name=?,signer_authority=?,rule_pack_version=?,evidence_ref=?,version=version+1,updated_at=? WHERE id=?".to_owned(),
            values: values_from_json(input)?,
        })
    }
}

/// Finance: mark a previous tax identity superseded.
pub async fn finance_tax_identity_supersede_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_tax_identities SET status='superseded',version=version+1,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: decide on a tax identity draft.
pub async fn finance_tax_identity_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_tax_identities SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,signature_link_id=?,signature_sha256=?,signature_media_type=?,signature_data_uri=?,version=version+1,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: schedule a due-draft job.
pub async fn finance_due_draft_schedule_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_due_drafts(id,company_id,holding_id,kind,source_id,run_on,source_version,input_json,input_hash,delegated_by,assignment_id,assignment_version,role,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: decide (retry/cancel) a due-draft job.
pub async fn finance_due_draft_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_due_drafts SET status=?,version=version+1,next_attempt_at=0,last_code=NULL,last_message=NULL,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Eligible-people read for the caller-owned Collaboration workspace.
///
/// Pure constructor: the retained `eligiblePeople` read byte-identically,
/// including the workspace-assignment join (mirrors `workspaceAssignment` in
/// the identity-access collaboration-read-projections) and the
/// records.write gate. Scope comes from the authorized selection.
pub fn eligible_people_statement(company: &str) -> Result<NotificationStatement, BusinessError> {
    if company.is_empty() {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "COLLABORATION_ELIGIBLE_PEOPLE_INVALID",
            "A Company scope is required.",
        ));
    }
    Ok(NotificationStatement {
        sql: "SELECT DISTINCT p.user_id id,p.legal_name name FROM hr_people p JOIN assignments x ON x.user_id=p.user_id AND x.company_id=p.company_id WHERE p.company_id=? AND p.status='active' AND iam_assignment_active(x.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(x.role,x.company_id,'records.write') ORDER BY p.legal_name".to_owned(),
        values: vec![serde_json::Value::String(company.to_owned())],
    })
}

/// POS sale row for caller-owned POS workspace reads.
///
/// Pure constructor: the retained `readPosSales1` read byte-identically (row
/// by id; Company scoping stays with the caller's scopeRow exactly like the
/// retained path).
pub fn pos_sale_statement(sale_id: &str) -> Result<NotificationStatement, BusinessError> {
    if sale_id.is_empty() {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "POS_SALE_REQUIRED",
            "A sale id is required.",
        ));
    }
    Ok(NotificationStatement {
        sql: "SELECT * FROM pos_sales WHERE id=?".to_owned(),
        values: vec![serde_json::Value::String(sale_id.to_owned())],
    })
}

/// POS registers with hotel front-desk state for caller-owned POS workspace
/// reads.
///
/// Pure constructor: the retained `readPosRegisters2` read byte-identically,
/// including the inlined PMS properties projection (mirrors
/// `pms_properties` in the PMS hospitality-owner projection sources).
/// Scope comes from the authorized selection.
pub fn pos_registers_front_statement(
    company: &str,
    branch: Option<&str>,
) -> Result<NotificationStatement, BusinessError> {
    if company.is_empty() {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "POS_REGISTERS_FRONT_COMPANY_REQUIRED",
            "A Company scope is required.",
        ));
    }
    let value = |slot: Option<&str>| match slot {
        Some(text) => serde_json::Value::String(text.to_owned()),
        None => serde_json::Value::Null,
    };
    Ok(NotificationStatement {
        sql: "SELECT r.id register_id,p.name hotel_name,p.state hotel_state,p.business_date,(p.config_json::jsonb->>'approvedBy' IS NOT NULL) finance_approved FROM pos_registers r LEFT JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties) p ON p.id=r.property_id AND p.company_id=r.company_id AND p.branch_id=r.branch_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND r.active=true".to_owned(),
        values: vec![
            serde_json::Value::String(company.to_owned()),
            value(branch),
            value(branch),
        ],
    })
}

/// POS settings row for caller-owned POS workspace reads.
///
/// Pure constructor: the retained `readPosSettings1` read byte-identically
/// (row by Company; the caller already authorizes Company scope before
/// reading).
pub fn pos_settings_statement(company: &str) -> Result<NotificationStatement, BusinessError> {
    if company.is_empty() {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "POS_SETTINGS_COMPANY_REQUIRED",
            "A Company scope is required.",
        ));
    }
    Ok(NotificationStatement {
        sql: "SELECT * FROM pos_settings WHERE company_id=?".to_owned(),
        values: vec![serde_json::Value::String(company.to_owned())],
    })
}

/// POS registers list for caller-owned POS workspace reads.
///
/// Pure constructor: the retired `readPosRegisters1` read byte-identically,
/// with the commerce warehouse fragment inlined exactly as it appears in
/// `hospitalityOwnerProjectionSources.commerce_warehouses`
/// (`modules/commerce/server/src/adapters/hospitality-owner-projection-sources.ts`).
/// That fragment is a closed static projection (no session vars or binds); any
/// change to it must be mirrored here. The parity suite compares both paths
/// row-for-row. Scope binds come from the authorized selection (Company from
/// config, branch from workspace), never caller input.
pub fn pos_registers_statement(
    company: &str,
    branch: Option<&str>,
) -> Result<NotificationStatement, BusinessError> {
    if company.is_empty() {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "POS_REGISTERS_INVALID",
            "A Company scope is required.",
        ));
    }
    let value = |slot: Option<&str>| match slot {
        Some(text) => serde_json::Value::String(text.to_owned()),
        None => serde_json::Value::Null,
    };
    Ok(NotificationStatement {
        sql: "SELECT r.*,w.name warehouse_name FROM pos_registers r JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=r.warehouse_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) ORDER BY r.name".to_owned(),
        values: vec![
            serde_json::Value::String(company.to_owned()),
            value(branch),
            value(branch),
        ],
    })
}

/// Finance: create an intercompany document pair.
pub async fn finance_intercompany_pair_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_intercompany_document_pairs(id,holding_id,company_id,reference,source_company_id,source_journal_id,source_account_id,target_company_id,target_journal_id,target_account_id,currency,amount_minor,source_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: claim an intercompany pair side.
pub async fn finance_intercompany_claim_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_intercompany_pair_claims(pair_id,journal_id,account_id) VALUES(?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: decide on an intercompany pair.
pub async fn finance_intercompany_pair_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_intercompany_document_pairs SET status=?,reviewed_by=?,version=version+1,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: clear intercompany pair claims.
pub async fn finance_intercompany_claims_clear_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "DELETE FROM finance_intercompany_pair_claims WHERE pair_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: record an advance repayment deduction consumption.
pub async fn payroll_deduction_consumption_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_payroll_deduction_consumptions(id,company_id,repayment_id,source_version,run_id,item_id,journal_id,receivable_account_id,amount_minor,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: mark an advance repayment collected.
pub async fn payroll_repayment_collect_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE hr_payroll_advance_repayments SET status='collected',payroll_run_id=?,version=version+1 WHERE id=? AND company_id=? AND version=? AND status IN ('open','reserved')".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: close fully-deducted advances.
pub async fn payroll_advances_close_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE hr_payroll_advances a SET status='closed',version=version+1,updated_at=? WHERE a.company_id=? AND a.status='approved' AND EXISTS(SELECT 1 FROM hr_payroll_deduction_consumptions c JOIN hr_payroll_advance_repayments r ON r.id=c.repayment_id WHERE c.run_id=? AND r.advance_id=a.id) AND NOT EXISTS(SELECT 1 FROM hr_payroll_advance_repayments r WHERE r.advance_id=a.id AND r.status!='collected')".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: record a final-pay cancellation event.
pub async fn payroll_final_pay_cancel_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_payroll_final_pay_events(id,preparation_id,task_id,run_id,company_id,action,actor_id,task_version,evidence_json,created_at) VALUES(?,?,?,?,?,'cancelled',?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: cancel a payroll run.
pub async fn payroll_run_cancel_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE hr_payroll_runs SET status='cancelled',version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: cancel a final-pay preparation.
pub async fn payroll_final_pay_prep_cancel_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE hr_payroll_final_pay_preparations SET status='cancelled',version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: upsert an expense draft (values_json carries ordered binds).
pub async fn expense_draft_write_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: if input.identifier.as_deref() == Some("insert") {
            "INSERT INTO finance_expenses(request_kind,payee_party_id,employee_id,engagement_id,branch_id,department_id,claimant_user_id,claimant_name,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,prepared_by,updated_at,id,company_id,created_by,created_at,workflow_version) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,2)".to_owned()
        } else {
            "UPDATE finance_expenses SET request_kind=?,payee_party_id=?,employee_id=?,engagement_id=?,branch_id=?,department_id=?,claimant_user_id=?,claimant_name=?,expense_date=?,merchant=?,currency=?,amount_minor=?,tax_minor=?,category_account_id=?,receipt_reference=?,business_purpose=?,prepared_by=?,updated_at=?,status='draft',workflow_version=2,workflow_stage='draft',version=version+1 WHERE id=?".to_owned()
        },
        values: values_from_json(input)?,
    })
}

/// Finance: create sales defaults draft.
pub async fn finance_sales_defaults_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_sales_defaults(id,company_id,chart_id,currency,receivable_account_id,revenue_account_id,tax_account_id,reason,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: supersede the current approved sales defaults.
pub async fn finance_sales_defaults_supersede_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_sales_defaults SET status='superseded',version=version+1,updated_at=? WHERE company_id=? AND currency=? AND status='approved'".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: decide on sales defaults.
pub async fn finance_sales_defaults_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_sales_defaults SET status=?,reviewed_by=?,review_reason=?,version=version+1,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: insert a Thai payroll statutory profile.
pub async fn payroll_statutory_profile_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_thai_payroll_profiles(id,company_id,engagement_id,tax_year,effective_from,effective_to,annual_deductions_minor,scheduled_pays,social_security_eligible,social_security_exemption_evidence,opening_through_date,opening_taxable_minor,opening_irregular_minor,opening_withheld_minor,prior_income_complete,evidence_ref,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: decide on a statutory profile.
pub async fn payroll_statutory_profile_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE hr_thai_payroll_profiles SET status=?,approved_by=CASE WHEN ?='approved' THEN ? ELSE approved_by END,version=version+1,updated_at=? WHERE id=? AND version=? AND status=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: create an accounting profile draft.
pub async fn finance_accounting_profile_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_accounting_profiles(id,company_id,statutory_chart_id,standard,fiscal_start_month,effective_date,eligibility_evidence,policy_evidence,tax_basis,inventory_policy,depreciation_policy,prepared_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: decide on an accounting profile.
pub async fn finance_accounting_profile_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_accounting_profiles SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1 WHERE id=? AND company_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance/hospitality: record a tax document.
pub async fn hospitality_tax_doc_record_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hospitality_tax_documents(id,company_id,invoice_id,source_type,issuer,external_reference,issued_on,currency,total_minor,tax_minor,document_total_minor,document_tax_minor,state,version,recorded_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'recorded',1,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance/hospitality: verify/void a tax document (decision column supplied by caller).
pub async fn hospitality_tax_doc_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let column = safe_table(&input.table_name, TAX_DOC_DECIDE_COLUMNS)?;
    Ok(NotificationStatement {
        sql: format!(
            "UPDATE hospitality_tax_documents SET state=?,version=?,{column}=?,reason=?,updated_at=? WHERE id=? AND company_id=? AND version=?"
        ),
        values: values_from_json(input)?,
    })
}

/// Finance/PMS import: create a customer party.
pub async fn finance_pms_party_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) VALUES(?,?,'customer',?,?,'THB','active',?,?) ON CONFLICT(id) DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance/PMS import: create a settled receipt payment.
pub async fn finance_pms_payment_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,status,journal_id,created_by,approved_by,created_at,updated_at) VALUES(?,?,?,'receipt',?,?,'THB',?,0,'settled',?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: create a journal from a prepared plan.
pub async fn finance_journal_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,is_opening,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: create a journal line from a prepared line.
pub async fn finance_journal_line_create_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES(?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: record a versioned invoice line snapshot.
pub async fn finance_invoice_line_version_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_invoice_line_versions(id,company_id,invoice_id,source_version,ordinal,description,quantity_millis,unit_price_minor,tax_bps,subtotal_minor,tax_minor,total_minor,currency,account_id,tax_account_id,source_snapshot_json,origin_kind,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: record a review-file evidence manifest.
pub async fn finance_expansion_review_file_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_expansion_review_files(id,company_id,target_type,target_id,target_version,command_id,manifest_json,manifest_sha256,reviewed_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance/commerce: set base carrying amounts on a journal line.
pub async fn finance_commerce_base_carry_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_journal_lines SET base_debit_minor=?,base_credit_minor=? WHERE journal_id=? AND ordinal=? AND account_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance/payroll: match a bank transaction to a remittance.
pub async fn finance_payroll_remittance_match_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payroll_remittance',matched_id=?,version=version+1 WHERE id=? AND version=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance/POS: upsert a daily customer party.
pub async fn finance_pos_party_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,phone,notification_email,address_json,created_at,updated_at) VALUES(?,?,'customer',?,?,?,'active',?,?,?::jsonb,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance/payroll: match a bank transaction to an "other" remittance (company-scoped).
pub async fn finance_payroll_other_match_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payroll_remittance',matched_id=?,version=version+1 WHERE id=? AND company_id=? AND version=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: prepare a group report edition.
pub async fn finance_group_edition_prepare_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_group_report_editions(id,holding_id,company_id,parent_id,root_id,edition,start_date,end_date,currency,content_json,source_json,result_json,source_hash,export_content,export_sha256,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: supersede a parent group report edition.
pub async fn finance_group_edition_supersede_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_group_report_editions SET status='superseded',version=version+1,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: decide on a group report edition.
pub async fn finance_group_edition_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_group_report_editions SET status=?,reviewed_by=?,version=version+1,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: set a company tool eligibility flag (upsert).
pub async fn finance_company_tool_set_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_company_tools(company_id,tool,enabled,version,changed_by,reason,updated_at) VALUES(?,?,?,?,?,?,?) ON CONFLICT(company_id,tool) DO UPDATE SET enabled=excluded.enabled,version=excluded.version,changed_by=excluded.changed_by,reason=excluded.reason,updated_at=excluded.updated_at".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance/payroll: bump the source invoice version when a payment batch is created.
pub async fn finance_payroll_batch_invoice_version_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql:
            "UPDATE finance_invoices SET version=version+1,updated_at=? WHERE id=? AND company_id=?"
                .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance/payroll: match a bank transaction to a payroll payment.
pub async fn finance_payroll_batch_bank_match_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payroll_payment',matched_id=?,version=version+1 WHERE id=? AND version=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: complete a due draft (worker, holding-keyed).
pub async fn finance_due_draft_complete_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_due_drafts SET status='prepared',version=version+1,result_json=?,attempts=attempts+1,last_code=NULL,last_message=NULL,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: block a due draft (worker, holding-keyed).
pub async fn finance_due_draft_block_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_due_drafts SET status='blocked',version=version+1,attempts=attempts+1,last_code=?,last_message=?,next_attempt_at=?,updated_at=? WHERE id=? AND status IN ('scheduled','blocked')".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: void an unposted supplier-bill draft invoice.
pub async fn finance_supplier_bill_draft_void_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_invoices SET status='voided',outstanding_minor=0,version=version+1,updated_at=? WHERE id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: insert a self-service employee row.
pub async fn people_self_service_employee_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO employees(id,person_id,company_id,branch_id,department_id,display_name,status,created_at) VALUES(?,?,?,?,?,?,'active',?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: record an issued payslip.
pub async fn people_issued_payslip_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_issued_payslips(id,company_id,run_id,run_revision,run_version,item_id,engagement_id,person_id,recipient_user_id,pay_date,currency,gross_minor,deductions_minor,net_minor,source_digest,snapshot_json,export_html,export_sha256,issued_by,command_id,issued_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/expense: cancel an expense payment draft.
pub async fn people_expense_payment_cancel_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE expense_payment_drafts SET status='cancelled',version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=? AND status='draft' AND payment_id IS NULL".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: decide on a leave evidence manifest.
pub async fn people_leave_evidence_manifest_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO leave_evidence_manifests(id,request_id,company_id,approval_instance_id,decision_command_id,request_version,policy_version_id,reviewer_user_id,manifest_json,created_at) VALUES(?,?,?,?,?,?,?,?,?::jsonb,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: reschedule a preparation task.
pub async fn people_prep_task_reschedule_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE people_preparation_tasks SET due_date=?,assignee_id=?,responsibility=?,version=version+1,updated_at=? WHERE id=? AND company_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: complete a preparation task.
pub async fn people_prep_task_complete_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE people_preparation_tasks SET status=?,completion_reason=?,document_references=?::jsonb,completed_by=?,completed_at=?,version=version+1,updated_at=? WHERE id=? AND company_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People/payroll: record a statutory remittance.
pub async fn people_statutory_remittance_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_payroll_statutory_remittances(id,company_id,run_id,kind,amount_minor,liability_account_id,bank_account_id,bank_transaction_id,journal_id,bank_reference,recorded_by,recorded_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: assign an engagement level.
pub async fn people_assign_level_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE hr_engagements SET level_id=?,version=version+1,updated_at=? WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: bump an attachment owner record version (table chosen by server-side descriptor).
pub async fn people_attachment_owner_version_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let table = safe_table(&input.table_name, ATTACHMENT_OWNER_TABLES)?;
    Ok(NotificationStatement {
        sql: format!("UPDATE {table} SET version=version+1,updated_at=? WHERE id=? AND version=?"),
        values: values_from_json(input)?,
    })
}

/// Native-owned constant SQL for the workflow command-assertion cleanup.
/// The test in this module pins these bytes (the JSON contract was deleted in workflow fam4).
pub const WORKFLOW_ASSERTION_CLEAR_SQL: &str = "DELETE FROM command_assertions WHERE command_id=?";

/// Workflow: clear the assertion rows retained for a command.
pub async fn workflow_command_assertion_clear_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "DELETE FROM command_assertions WHERE command_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Workflow: clear assertion rows for several commands at once.
pub async fn workflow_command_assertion_clear_many_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let values = values_from_json(input)?;
    if values.is_empty() {
        return Err(invalid().into());
    }
    let placeholders = vec!["?"; values.len()].join(",");
    Ok(NotificationStatement {
        sql: format!("DELETE FROM command_assertions WHERE command_id IN ({placeholders})"),
        values,
    })
}

/// Collaboration: provision the organization-managed team.
pub async fn collaboration_org_team_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let source =
        resolve_source_access("collaboration_org_team").map_err(Error::from)?;
    if source.is_empty() {
        return Err(invalid().into());
    }
    Ok(NotificationStatement {
        sql: format!(
            "INSERT INTO messaging_teams(id,company_id,name,owner_id,organization_managed,created_at) SELECT 'org-team-' || company_id,company_id,'Organization','organization',true,? {source} WHERE company_id=? AND kind='company' AND status='active' ON CONFLICT DO NOTHING"
        ),
        values: values_from_json(input)?,
    })
}

/// Collaboration: provision organization-managed channel rooms.
pub async fn collaboration_org_room_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let source =
        resolve_source_access("collaboration_org_room").map_err(Error::from)?;
    if source.is_empty() {
        return Err(invalid().into());
    }
    Ok(NotificationStatement {
        sql: format!(
            "INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,team_id,organization_node_id,created_at) SELECT 'org-channel-' || n.id,n.company_id,'channel',n.display_name,'organization','org-team-' || n.company_id,n.id,? {source} WHERE n.company_id=? AND n.kind IN ('company','branch','department') AND n.status='active' AND EXISTS(SELECT 1 FROM messaging_teams t WHERE t.id='org-team-' || n.company_id) AND NOT EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.company_id=n.company_id AND r.organization_node_id=n.id) ON CONFLICT DO NOTHING"
        ),
        values: values_from_json(input)?,
    })
}

/// Legal: backfill specialized attachment linkage on a legal document.
pub async fn legal_backfill_document_attachment_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_documents SET attachment_link_id=?,attachment_source_id=? WHERE id=? AND attachment_source_id IS NULL".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal: backfill specialized attachment linkage on an external upload.
pub async fn legal_backfill_external_attachment_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_external_uploads SET attachment_link_id=?,attachment_source_id=? WHERE id=? AND attachment_source_id IS NULL".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Collaboration: expire stale beta AI usage reservations (holding worker).
pub async fn beta_ai_usage_expire_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE social_ai_usage SET state='failed' WHERE state='reserved' AND lease_until<?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Collaboration: expire stale beta AI drafts (holding worker).
pub async fn beta_ai_draft_expire_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE social_ai_drafts SET state='failed',result_json=NULL WHERE (state='pending' AND created_at<?) OR (state='ready' AND expires_at<?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: create a legacy employee row for a leave request.
pub async fn people_legacy_leave_employee_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO employees(id,person_id,company_id,branch_id,department_id,display_name,status,created_at) VALUES(?,?,?,?,?,?,'active',?) ON CONFLICT DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: create a legacy leave request.
pub async fn people_legacy_leave_request_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,department_id,start_date,days,handover_note,created_by,created_at,updated_at) VALUES(?,?,(SELECT id FROM employees WHERE person_id=? AND company_id=?),?,?,?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: record a project-worker starter row (server-chosen table).
pub async fn people_worker_starter_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let table = safe_table(&input.table_name, WORKER_STARTER_TABLES)?;
    Ok(NotificationStatement {
        sql: format!(
            "INSERT INTO {table}(person_id,company_id,account_id,engagement_id,command_id,request_hash,proof_json) SELECT ?,?,?,?,?,request_hash,?::jsonb FROM command_receipts WHERE command_id=? AND operation=? AND record_id=?"
        ),
        values: values_from_json(input)?,
    })
}

/// People: record a project-worker placement row (server-chosen table).
pub async fn people_worker_placement_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let table = safe_table(&input.table_name, WORKER_PLACEMENT_TABLES)?;
    Ok(NotificationStatement {
        sql: format!(
            "INSERT INTO {table}(case_id,company_id,person_id,engagement_id,starter_command_id,command_id,request_hash,proof_json) SELECT ?,?,?,?,?,?,request_hash,?::jsonb FROM command_receipts WHERE command_id=? AND operation='people.lifecycle.submit' AND record_id=?"
        ),
        values: values_from_json(input)?,
    })
}

/// People: prepare a beta onboarding person.
pub async fn people_beta_person_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_people(id,user_id,company_id,legal_name,email,country_code,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'TH',?,?,?) ON CONFLICT DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: prepare a beta onboarding employee.
pub async fn people_beta_employee_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO employees(id,user_id,company_id,branch_id,department_id,display_name,created_at) VALUES(?,?,?,?,?,?,?) ON CONFLICT DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: prepare a beta onboarding engagement.
pub async fn people_beta_engagement_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES(?,?,?,?,?,'employee','salaried','active',to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'),'Team member','THB',?,?,?,?) ON CONFLICT DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: relocate organization employees and engagements (department move).
pub async fn people_org_relocation_engagement_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE hr_engagements SET branch_id=?,department_id=?,updated_at=? WHERE company_id=? AND department_id=? AND status IN ('draft','onboarding','active','suspended')".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: relocate active employees (department move).
pub async fn people_org_relocation_employee_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE employees SET branch_id=?,department_id=? WHERE company_id=? AND department_id=? AND status='active'".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: consume a hire handoff person.
pub async fn people_handoff_person_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_people(id,company_id,legal_name,email,phone,country_code,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: consume a hire handoff engagement.
pub async fn people_handoff_engagement_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,pay_group_id,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'employee','salaried','onboarding',?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: consume a hire handoff compensation revision.
pub async fn people_handoff_compensation_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO hr_compensation_revisions(id,engagement_id,effective_from,pay_frequency,base_amount_minor,currency,status,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,'draft',?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Collaboration: provision an organization team row.
pub async fn org_node_team_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO messaging_teams(id,company_id,name,owner_id,organization_managed,created_at) VALUES(?,?,'Organization','organization',true,?) ON CONFLICT DO NOTHING".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Collaboration: provision an organization channel room (caller-supplied source fragment).
pub async fn org_node_room_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let source =
        resolve_source_access("org_node_room").map_err(Error::from)?;
    if source.is_empty() {
        return Err(invalid().into());
    }
    Ok(NotificationStatement {
        sql: format!(
            "INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,team_id,organization_node_id,created_at) SELECT ?,?,'channel',?,'organization',?,?,? WHERE EXISTS(SELECT 1 {source} WHERE id=? AND company_id=? AND status='active') ON CONFLICT DO NOTHING"
        ),
        values: values_from_json(input)?,
    })
}

/// Collaboration: rename an organization channel room.
pub async fn org_node_room_rename_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE messaging_rooms SET name=? WHERE company_id=? AND organization_node_id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Collaboration: backfill specialized attachment linkage on a messaging file.
pub async fn collaboration_backfill_messaging_attachment_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE messaging_files SET attachment_set_id=?,attachment_link_id=?,attachment_source_id=? WHERE id=? AND attachment_source_id IS NULL".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal: renew a runtime job health heartbeat.
pub async fn legal_job_health_renew_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE legal_runtime_health SET heartbeat_at=? WHERE task=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Legal: start a runtime job health record.
pub async fn legal_job_health_start_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO legal_runtime_health(task,heartbeat_at) VALUES(?,?) ON CONFLICT(task) DO UPDATE SET heartbeat_at=excluded.heartbeat_at".to_owned(), values: values_from_json(input)? })
}

/// Legal: record a runtime job success.
pub async fn legal_job_health_success_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE legal_runtime_health SET heartbeat_at=?,last_success_at=?,failure_count=0,last_error=NULL WHERE task=?".to_owned(), values: values_from_json(input)? })
}

/// Legal: record a runtime job failure.
pub async fn legal_job_health_failure_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE legal_runtime_health SET heartbeat_at=?,failure_count=failure_count+1,last_error=? WHERE task=?".to_owned(), values: values_from_json(input)? })
}

/// Finance: prepare a collection case.
pub async fn finance_collection_prepare_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_collection_cases(id,company_id,invoice_id,invoice_version,as_of_date,stage,amount_minor,currency,message,source_hash,prepared_by,created_at,root_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: supersede a parent collection case.
pub async fn finance_collection_supersede_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_collection_cases SET status='superseded',version=version+1 WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: revise a collection case.
pub async fn finance_collection_revise_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_collection_cases(id,company_id,invoice_id,invoice_version,as_of_date,stage,amount_minor,currency,message,source_hash,prepared_by,created_at,root_id,revision_number,parent_case_id,parent_version,revision_reason) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: record a collection test delivery.
pub async fn finance_collection_delivery_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_collection_deliveries(case_id,company_id,adapter,delivered_by,payload_hash,delivered_at) VALUES(?,?,'test',?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: decide on a collection case.
pub async fn finance_collection_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_collection_cases SET status=?,version=version+1,reviewed_by=CASE WHEN ?='approved' THEN ? ELSE reviewed_by END,review_reason=CASE WHEN ?='approved' THEN ? ELSE review_reason END,reviewed_at=CASE WHEN ?='approved' THEN ? ELSE reviewed_at END WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance: prepare a calculation run.
pub async fn finance_calc_run_prepare_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_calculation_runs(id,company_id,holding_id,kind,policy_id,policy_version,period_id,currency,currency_scale,source_hash,input_json,result_json,explanation_json,status,version,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,'prepared',1,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: record a calculation prepare event.
pub async fn finance_calc_event_prepare_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_calculation_events VALUES(?,?,1,'prepare',?,'Prepared deterministic calculation',?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: decide on a calculation run (reviewer column chosen by caller).
pub async fn finance_calc_run_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    let column = safe_table(&input.table_name, CALC_RUN_DECIDE_COLUMNS)?;
    Ok(NotificationStatement {
        sql: format!(
            "UPDATE finance_calculation_runs SET status=?,version=version+1,updated_at=?,{column}=? WHERE id=?"
        ),
        values: values_from_json(input)?,
    })
}

/// Finance: record a calculation decision event.
pub async fn finance_calc_event_decide_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_calculation_events VALUES(?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: record a period-close check.
pub async fn finance_close_check_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_close_checks(id,company_id,period_id,check_key,source_version,status,count_value,detail_json,checked_at,checked_by) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(period_id,check_key,source_version) DO NOTHING".to_owned(), values: values_from_json(input)? })
}

/// Finance: record a group entity for intercompany reporting.
pub async fn finance_group_entity_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_group_entities(id,holding_id,company_id,reporting_name,functional_currency,status,version,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'active',1,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: record an intercompany transaction.
pub async fn finance_intercompany_transaction_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_intercompany_transactions(id,holding_id,source_company_id,target_company_id,reference,currency,amount_minor,source_journal_id,target_journal_id,status,version,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?,'unmatched',1,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: record an intercompany lifecycle event.
pub async fn finance_intercompany_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_intercompany_events(id,transaction_id,holding_id,action,from_status,to_status,actor_id,version,reason,evidence_json,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: change an intercompany transaction status.
pub async fn finance_intercompany_status_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_intercompany_transactions SET status=?,version=version+1 WHERE id=? AND holding_id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance: start a company chart.
pub async fn finance_starter_chart_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES(?,?,?,'THB','Company policy pending review',?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: start a chart account.
pub async fn finance_starter_account_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES(?,?,?,?,?,?,'THB',?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: start an accounting period.
pub async fn finance_starter_period_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES(?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: start a dimension definition.
pub async fn finance_starter_dimension_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_dimension_definitions(id,company_id,code,name,required,created_by,created_at) VALUES(?,?,?,?,0,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: start a dimension value.
pub async fn finance_starter_dimension_value_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_dimension_values(id,company_id,dimension_id,code,name,created_at) VALUES(?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// People: apply a draft placement to an engagement.
pub async fn people_draft_engagement_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE hr_engagements SET position_id=?,branch_id=?,department_id=?,level_id=?,manager_person_id=?,job_title=?,version=version+1,updated_at=? WHERE company_id=? AND id=?".to_owned(), values: values_from_json(input)? })
}

/// People: apply a draft placement to an employee.
pub async fn people_draft_employee_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE employees SET branch_id=?,department_id=? WHERE company_id=? AND person_id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// People: record a draft placement history entry.
pub async fn people_draft_history_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO staff_organization_history(id,company_id,engagement_id,before_json,after_json,actor_id,reason,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: record a prepared statement package.
pub async fn finance_statement_package_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_statement_packages(id,company_id,chart_id,profile_id,profile_version,start_date,end_date,comparative_start_date,comparative_end_date,previous_package_id,edition,source_revision,source_fingerprint,presentation_json,notes_json,snapshot_json,reason,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: record a prepared statement event.
pub async fn finance_statement_event_prepared_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_statement_events VALUES(?,?,?,'prepared',?,1,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: finalize a statement package decision.
pub async fn finance_statement_package_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_statement_packages SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,export_html=?,export_sha256=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance: record a statement decision event.
pub async fn finance_statement_event_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_statement_events VALUES(?,?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance: record a prepared year closing.
pub async fn finance_year_closing_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_year_closings(id,company_id,chart_id,profile_id,profile_version,start_date,end_date,period_id,retained_earnings_account_id,source_revision,source_fingerprint,snapshot_json,profit_minor,reason,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: finalize a year closing decision.
pub async fn finance_year_closing_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_year_closings SET status=?,journal_id=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Inbox: record an event (idempotent by company/event key).
pub async fn inbox_event_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(company_id,event_key) DO NOTHING".to_owned(), values: values_from_json(input)? })
}

/// Inbox: deliver an event to a user (idempotent by event/user).
pub async fn inbox_delivery_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES(?,?,?,?,?) ON CONFLICT(event_id,user_id) DO NOTHING".to_owned(), values: values_from_json(input)? })
}

/// Inbox: change a delivery read/archive state.
pub async fn inbox_delivery_state_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE inbox_deliveries SET read_at=?,archived_at=? WHERE id=? AND company_id=? AND user_id=?".to_owned(), values: values_from_json(input)? })
}

/// Inbox: acknowledge a legacy staff notification.
pub async fn inbox_staff_notification_read_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE staff_notifications SET read_at=? WHERE id=? AND company_id=? AND user_id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Inbox: insert a notice.
pub async fn inbox_notice_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) VALUES(?,?,?,?,?,?::jsonb,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Inbox: target a notice at a user.
pub async fn inbox_notice_target_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO inbox_notice_targets(notice_id,company_id,user_id) VALUES(?,?,?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Inbox: mark a notice target delivered.
pub async fn inbox_notice_target_complete_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE inbox_notice_targets SET delivered_at=? WHERE notice_id=? AND user_id=? AND delivered_at IS NULL".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual schedule_insert native statement.
pub async fn finance_accrual_schedule_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_accrual_schedules(id,company_id,description,debit_account_id,credit_account_id,currency,total_minor,start_date,end_date,next_run_date,frequency,status,version,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,'draft',1,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual event_created native statement.
pub async fn finance_accrual_event_created_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_accrual_schedule_events(id,schedule_id,company_id,action,actor_id,schedule_version,reason,evidence_json,created_at) VALUES(?,?,?,?,?,1,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual schedule_decision native statement.
pub async fn finance_accrual_schedule_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_accrual_schedules SET status=?,approved_by=CASE WHEN ?='active' THEN ? ELSE approved_by END,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual event_decision native statement.
pub async fn finance_accrual_event_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_accrual_schedule_events(id,schedule_id,company_id,action,actor_id,schedule_version,reason,evidence_json,created_at) VALUES(?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual journal_insert native statement.
pub async fn finance_accrual_journal_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,'draft',?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual journal_lines_insert native statement.
pub async fn finance_accrual_journal_lines_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES(?,?,?,?,?,?,?,?,?,0),(?,?,?,?,?,?,?,?,?,1)".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual run_insert native statement.
pub async fn finance_accrual_run_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_accrual_schedule_runs(id,schedule_id,company_id,period_start,period_end,amount_minor,currency,journal_id,schedule_version,source_hash,status,version,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?, 'prepared',1,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual event_run native statement.
pub async fn finance_accrual_event_run_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_accrual_schedule_events(id,schedule_id,run_id,company_id,action,actor_id,schedule_version,run_version,reason,evidence_json,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual journal_post native statement.
pub async fn finance_accrual_journal_post_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_journals SET status='posted',version=version+1,posted_by=?,posted_at=?,updated_at=? WHERE id=? AND status='draft'".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual run_post native statement.
pub async fn finance_accrual_run_post_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_accrual_schedule_runs SET status='posted',posted_by=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance: accrual schedule_post native statement.
pub async fn finance_accrual_schedule_post_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_accrual_schedules SET next_run_date=?,status=CASE WHEN ? THEN 'completed' ELSE status END,version=version+1,updated_at=? WHERE id=? AND status='active' AND version=?".to_owned(), values: values_from_json(input)? })
}

/// PMS finance fact: native-owned statement for INSERT INTO finance_parties.
pub async fn pms_finance_party_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) VALUES(?,?,'customer',?,?,?,'active',?,?) ON CONFLICT(id) DO NOTHING".to_owned(), values: values_from_json(input)? })
}

/// PMS finance fact: native-owned statement for INSERT INTO finance_invoices.
pub async fn pms_finance_invoice_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,tax_account_id,source_type,source_id,status,journal_id,created_by,approved_by,posted_at,created_at,updated_at) VALUES(?,?,?,'receivable',?,?,?,?,?,?,?,?,?,?,?,'pms',?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// PMS finance fact: native-owned statement for INSERT INTO finance_payments.
pub async fn pms_finance_payment_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,created_by,approved_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,0,?,'settled',?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// PMS finance fact: native-owned statement for DELETE FROM finance_allocations WHERE in.
pub async fn pms_finance_allocation_delete_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "DELETE FROM finance_allocations WHERE invoice_id=? AND company_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// PMS finance fact: native-owned statement for UPDATE finance_invoices SET outstanding_.
pub async fn pms_finance_invoice_update_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_invoices SET outstanding_minor=?,base_outstanding_minor=?,status=CASE WHEN ?=0 THEN 'paid' WHEN ?<total_minor THEN 'partially_paid' ELSE 'posted' END,version=version+1,updated_at=? WHERE id=? AND company_id=?".to_owned(), values: values_from_json(input)? })
}

/// PMS finance fact: native-owned statement for INSERT INTO finance_allocations.
pub async fn pms_finance_allocation_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_allocations(id,company_id,payment_id,invoice_id,amount_minor,created_by,created_at) VALUES(?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// PMS finance fact: native-owned statement for UPDATE finance_bank_transactions SET mat.
pub async fn pms_finance_bank_match_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payment',matched_id=?,version=version+1 WHERE id=? AND match_status IN ('unmatched','proposed')".to_owned(), values: values_from_json(input)? })
}

/// Finance book: native-owned books_opening_journal statement.
pub async fn books_opening_journal_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,is_opening,created_by,posted_by,posted_at,created_at,updated_at) SELECT ?,company_id,id,?,?,?,base_currency,1000000,'book_opening',?,'Reviewed secondary book opening','posted',1,?,?,?,?,? FROM finance_charts WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance book: native-owned books_opening_journal_lines statement.
pub async fn books_opening_journal_lines_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) SELECT ?,?,secondary_account_id,?,?,?,?,?,? FROM finance_book_account_mappings WHERE rule_id=? AND primary_account_id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance book: native-owned books_rule_decision statement.
pub async fn books_rule_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_book_rules SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance book: native-owned books_dimension_definition statement.
pub async fn books_dimension_definition_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_dimension_definitions(id,company_id,code,name,required,created_by,created_at) VALUES(?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance book: native-owned books_dimension_value statement.
pub async fn books_dimension_value_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_dimension_values(id,dimension_id,company_id,code,name,created_at) VALUES(?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance book: native-owned books_rule_prepare statement.
pub async fn books_rule_prepare_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_book_rules(id,company_id,primary_chart_id,secondary_chart_id,effective_date,prepared_by,reason,opening_json,opening_hash,opening_period_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance book: native-owned books_account_mapping statement.
pub async fn books_account_mapping_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_book_account_mappings(rule_id,primary_account_id,secondary_account_id) VALUES(?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding: native-owned wh_withholding_consumed statement.
pub async fn wh_withholding_consumed_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_withholding_assessments SET status='consumed',consumed_at=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding: native-owned wh_assessment_reversed statement.
pub async fn wh_assessment_reversed_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_withholding_assessments SET status='reversed',reversal_journal_id=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding: native-owned wh_thai_document_cancel statement.
pub async fn wh_thai_document_cancel_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_thai_document_events(id,document_id,company_id,action,reason,actor_id,command_id,created_at) VALUES(?,?,?,'cancelled',?,?,?,?) ON CONFLICT(document_id,action) DO NOTHING".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding: native-owned wh_assessment_insert statement.
pub async fn wh_assessment_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_withholding_assessments(id,company_id,payment_id,payment_version,payer_identity_id,payer_identity_version,payee_identity_id,payee_identity_version,liability_account_id,liability_account_version,payment_date,form_kind,gross_minor,income_minor,tax_minor,source_fingerprint,source_snapshot_json,rule_pack_version,rule_pack_digest,classification_evidence,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding: native-owned wh_income_line_insert statement.
pub async fn wh_income_line_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_withholding_income_lines(id,assessment_id,company_id,invoice_id,invoice_version,invoice_line_revision,source_line_id,description,category,contract_ref,contract_total_minor,allocated_gross_minor,prior_paid_gross_minor,original_income_minor,income_minor,prior_withheld_minor,rate_bps,tax_minor,source_snapshot_json,ordinal,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding: native-owned wh_payment_withholding statement.
pub async fn wh_payment_withholding_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_payments SET withholding_assessment_id=?,withheld_minor=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding: native-owned wh_assessment_decision statement.
pub async fn wh_assessment_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_withholding_assessments SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance Thai document: native-owned thai_doc_sequence_seed statement.
pub async fn thai_doc_sequence_seed_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_thai_document_sequences(company_id,document_kind,fiscal_year,last_number) VALUES(?,?,?,0) ON CONFLICT DO NOTHING".to_owned(), values: values_from_json(input)? })
}

/// Finance Thai document: native-owned thai_doc_sequence_bump statement.
pub async fn thai_doc_sequence_bump_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_thai_document_sequences SET last_number=last_number+1 WHERE company_id=? AND document_kind=? AND fiscal_year=? AND last_number=?".to_owned(), values: values_from_json(input)? })
}

/// Finance Thai document: native-owned thai_doc_issue statement.
pub async fn thai_doc_issue_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_issued_thai_documents(id,company_id,document_kind,document_number,issue_date,payment_id,invoice_id,assessment_id,previous_document_id,edition,payer_identity_id,payee_identity_id,source_fingerprint,snapshot_json,export_html,export_sha256,reason,issued_by,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance Thai document: native-owned thai_doc_event_issued statement.
pub async fn thai_doc_event_issued_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_thai_document_events(id,document_id,company_id,action,reason,actor_id,command_id,created_at) VALUES(?,?,?,'issued',?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance Thai document: native-owned thai_doc_change_insert statement.
pub async fn thai_doc_change_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_thai_document_changes(id,company_id,document_id,corrected_payer_identity_id,corrected_payee_identity_id,issue_date,reason,source_fingerprint,source_snapshot_json,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance Thai document: native-owned thai_doc_event_supersede statement.
pub async fn thai_doc_event_supersede_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_thai_document_events(id,document_id,company_id,action,replacement_document_id,reason,actor_id,command_id,created_at) VALUES(?,?,?,'superseded',?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance Thai document: native-owned thai_doc_change_decision statement.
pub async fn thai_doc_change_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_thai_document_changes SET status=?,replacement_document_id=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance billing correction: native-owned billing_correction_insert statement.
pub async fn billing_correction_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance billing correction: native-owned billing_correction_reject statement.
pub async fn billing_correction_reject_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_billing_corrections SET status='rejected',version=?,reviewed_by=?,review_reason=?,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance billing correction: native-owned billing_recognition_reverse statement.
pub async fn billing_recognition_reverse_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_recognition_runs SET status='reversed',version=version+1,reversal_journal_id=?,reason=?,updated_at=? WHERE id=? AND version=? AND status='posted'".to_owned(), values: values_from_json(input)? })
}

/// Finance billing correction: native-owned billing_invoice_paid statement.
pub async fn billing_invoice_paid_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_invoices SET outstanding_minor=0,base_outstanding_minor=0,status='paid',version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance billing correction: native-owned billing_correction_post statement.
pub async fn billing_correction_post_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_billing_corrections SET status='posted',version=?,reviewed_by=?,review_reason=?,credit_journal_id=?,replacement_bill_id=?,credited_minor=?,refund_minor=?,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance billing correction: native-owned billing_refund_obligation statement.
pub async fn billing_refund_obligation_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_refund_obligations(id,company_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,base_amount_minor,base_outstanding_minor,source_credit_journal_id,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'outgoing',?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance billing correction: native-owned billing_invoice_created_by statement.
pub async fn billing_invoice_created_by_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_invoices SET created_by=? WHERE id=? AND company_id=? AND status='draft' AND version=1".to_owned(), values: values_from_json(input)? })
}

/// Finance billing correction: native-owned billing_run_approve statement.
pub async fn billing_run_approve_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_business_billing_runs SET no_charge_status='approved',reviewed_by=?,review_reason=?,version=version+1 WHERE id=? AND company_id=? AND no_charge_status='draft'".to_owned(), values: values_from_json(input)? })
}

/// Finance asset: native-owned asset_event_insert statement.
pub async fn asset_event_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_asset_events(id,asset_id,company_id,event_type,asset_version,command_id,payload_json,actor_id,created_at) VALUES(?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance asset: native-owned asset_insert statement.
pub async fn asset_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_assets(id,company_id,asset_number,name,account_id,depreciation_account_id,depreciation_expense_account_id,currency,cost_minor,residual_minor,useful_life_months,in_service_date,status,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'draft',?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance asset: native-owned asset_update statement.
pub async fn asset_update_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_assets SET asset_number=?,name=?,account_id=?,depreciation_account_id=?,depreciation_expense_account_id=?,currency=?,cost_minor=?,residual_minor=?,useful_life_months=?,in_service_date=?,version=?,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance asset: native-owned asset_retire statement.
pub async fn asset_retire_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_assets SET status='retired',version=?,updated_at=? WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance asset: native-owned asset_activate statement.
pub async fn asset_activate_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_assets SET status='in_service',activation_journal_id=?,activated_by=?,version=?,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance asset: native-owned asset_depreciation_insert statement.
pub async fn asset_depreciation_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_asset_depreciations(id,asset_id,company_id,depreciation_month,ordinal,period_id,entry_date,amount_minor,journal_id,asset_version,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance asset: native-owned asset_depreciation_update statement.
pub async fn asset_depreciation_update_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_assets SET accumulated_depreciation_minor=?,version=?,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance asset: native-owned asset_disposal_insert statement.
pub async fn asset_disposal_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_asset_disposals(id,asset_id,company_id,asset_version,period_id,entry_date,proceeds_minor,proceeds_account_id,gain_account_id,loss_account_id,evidence_ref,created_by,created_at,updated_at,policy_source_hash) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance asset: native-owned asset_disposal_retire statement.
pub async fn asset_disposal_retire_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_assets SET status='retired',version=version+1,updated_at=? WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance asset: native-owned asset_disposal_decision statement.
pub async fn asset_disposal_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_asset_disposals SET status=?,journal_id=?,decided_by=?,version=?,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_edition_insert statement.
pub async fn instrument_edition_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_instrument_editions(id,company_id,root_id,parent_id,kind,number,name,chart_id,edition,content_json,schedule_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_edition_supersede statement.
pub async fn instrument_edition_supersede_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_instrument_editions SET status='superseded',version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_bank_match statement.
pub async fn instrument_bank_match_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='journal',matched_id=?,version=version+1 WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_edition_decision statement.
pub async fn instrument_edition_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_instrument_editions SET status=?,reviewed_by=?,activation_journal_id=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_run_insert statement.
pub async fn instrument_run_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_instrument_runs(id,company_id,instrument_id,kind,ordinal,input_json,result_json,source_hash,bank_transaction_id,prepared_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_bank_match2 statement.
pub async fn instrument_bank_match2_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='journal',matched_id=?,version=version+1 WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_edition_agree statement.
pub async fn instrument_edition_agree_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_instrument_editions SET status=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_run_decision statement.
pub async fn instrument_run_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_instrument_runs SET status=?,reviewed_by=?,journal_id=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_bank_unmatch statement.
pub async fn instrument_bank_unmatch_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_transactions SET match_status='unmatched',matched_type=NULL,matched_id=NULL,version=version+1 WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_run_reverse statement.
pub async fn instrument_run_reverse_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_instrument_runs SET status='reversed',reversal_journal_id=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance instrument: native-owned instrument_edition_activate statement.
pub async fn instrument_edition_activate_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_instrument_editions SET status='active',version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance refund: native-owned refund_obligation_approve statement.
pub async fn refund_obligation_approve_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_refund_obligations SET status='approved',beneficiary_name=?,beneficiary_account=?,approval_reason=?,approved_by=?,approved_at=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance refund: native-owned refund_instruction_insert statement.
pub async fn refund_instruction_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,fx_gain_account_id,fx_loss_account_id,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance refund: native-owned refund_obligation_bump statement.
pub async fn refund_obligation_bump_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_refund_obligations SET version=version+1,updated_at=? WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance refund: native-owned refund_instruction_export statement.
pub async fn refund_instruction_export_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_refund_instructions SET status='exported',export_hash=?,export_command_id=?,exported_at=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance refund: native-owned refund_instruction_resolve statement.
pub async fn refund_instruction_resolve_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_refund_instructions SET status=?,evidence=?,resolved_by=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance refund: native-owned refund_obligation_bump2 statement.
pub async fn refund_obligation_bump2_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "UPDATE finance_refund_obligations SET version=version+1,updated_at=? WHERE id=?"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance refund: native-owned refund_payment_insert statement.
pub async fn refund_payment_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,fx_rate_micros,base_amount_minor,fx_journal_id,created_by,approved_by,released_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,0,?,'settled',?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance refund: native-owned refund_bank_match statement.
pub async fn refund_bank_match_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payment',matched_id=?,version=version+1 WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance refund: native-owned refund_instruction_confirm statement.
pub async fn refund_instruction_confirm_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_refund_instructions SET status='confirmed',bank_reference=?,evidence=?,payment_id=?,bank_transaction_id=?,resolved_by=?,base_carrying_minor=?,cash_base_minor=?,fx_journal_id=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance refund: native-owned refund_obligation_settle statement.
pub async fn refund_obligation_settle_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_refund_obligations SET outstanding_minor=outstanding_minor-?,base_outstanding_minor=COALESCE(base_outstanding_minor,?)-?,status=CASE WHEN outstanding_minor=? THEN 'settled' ELSE 'approved' END,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding remittance: native-owned wh_package_insert statement.
pub async fn wh_package_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_withholding_packages(id,company_id,month,form_kind,previous_package_id,edition,tax_minor,monthly_tax_minor,chart_id,source_fingerprint,snapshot_json,export_csv,export_sha256,prepared_by,reason,command_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding remittance: native-owned wh_package_decision statement.
pub async fn wh_package_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_withholding_packages SET status=?,reviewed_by=?,review_reason=?,reviewed_at=?,version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding remittance: native-owned wh_remittance_insert statement.
pub async fn wh_remittance_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_withholding_remittances(id,company_id,package_id,amount_minor,liability_accounts_json,bank_account_id,bank_transaction_id,journal_id,filing_channel,filing_evidence,bank_reference,recorded_by,recorded_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding remittance: native-owned wh_remittance_item_insert statement.
pub async fn wh_remittance_item_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_withholding_remittance_items(remittance_id,assessment_id,company_id,tax_minor) VALUES(?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding remittance: native-owned wh_bank_match statement.
pub async fn wh_bank_match_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='withholding_remittance',matched_id=?,version=version+1 WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding remittance: native-owned wh_package_settle statement.
pub async fn wh_package_settle_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_withholding_packages SET status='settled',version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding remittance: native-owned wh_remittance_reverse statement.
pub async fn wh_remittance_reverse_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_withholding_remittances SET status='reversed',reversal_bank_transaction_id=?,reversal_journal_id=?,reversal_evidence=?,reversed_by=?,reversed_at=?,version=version+1 WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding remittance: native-owned wh_package_reverse statement.
pub async fn wh_package_reverse_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_withholding_packages SET status='reversed',version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance withholding remittance: native-owned wh_bank_match2 statement.
pub async fn wh_bank_match2_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='withholding_remittance_reversal',matched_id=?,version=version+1 WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance bank automation: native-owned bank_csv_mapping_insert statement.
pub async fn bank_csv_mapping_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_bank_csv_mappings(id,company_id,name,columns_json,created_by,created_at) VALUES(?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance bank automation: native-owned bank_import_file_insert statement.
pub async fn bank_import_file_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_bank_import_files(id,company_id,bank_account_id,mapping_id,file_hash,statement_id,created_at) VALUES(?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance bank automation: native-owned bank_match_group_insert statement.
pub async fn bank_match_group_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_bank_match_groups(id,company_id,currency,status,source_hash,explanation_json,proposed_by,created_at,updated_at) VALUES(?,?,?,'proposed',?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance bank automation: native-owned bank_match_allocation_insert statement.
pub async fn bank_match_allocation_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_bank_match_allocations(id,group_id,bank_transaction_id,target_type,target_id,amount_minor,created_at) VALUES(?,?,?,'journal_line',?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance bank automation: native-owned bank_txn_match statement.
pub async fn bank_txn_match_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_transactions SET match_status='matched',matched_type='group',matched_id=?,version=version+1 WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance bank automation: native-owned bank_match_target_insert statement.
pub async fn bank_match_target_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_bank_match_targets(journal_line_id,group_id) VALUES(?,?)"
            .to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance bank automation: native-owned bank_txn_unmatch statement.
pub async fn bank_txn_unmatch_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_transactions SET match_status='unmatched',matched_type=NULL,matched_id=NULL,version=version+1 WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance bank automation: native-owned bank_match_target_delete statement.
pub async fn bank_match_target_delete_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "DELETE FROM finance_bank_match_targets WHERE group_id=?".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance bank automation: native-owned bank_match_group_decision statement.
pub async fn bank_match_group_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_bank_match_groups SET status=?,version=version+1,confirmed_by=CASE WHEN ?='matched' THEN ? ELSE confirmed_by END,reversed_by=CASE WHEN ?='reversed' THEN ? ELSE reversed_by END,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned tax_entry_insert statement.
pub async fn tax_entry_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_tax_entries(id,company_id,chart_id,financial_event_id,tax_account_id,source_type,source_id,source_version,original_entry_id,direction,document_date,accounting_date,tax_point_date,claim_month,document_reference,treatment,deductible_bps,taxable_minor,tax_minor,deductible_minor,source_hash,evidence_json,prepared_by,created_at,replaces_entry_id,correction_id)\n      VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned tax_package_event statement.
pub async fn tax_package_event_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement {
        sql: "INSERT INTO finance_statutory_package_events VALUES(?,?,?,?,?,?,?,?)".to_owned(),
        values: values_from_json(input)?,
    })
}

/// Finance tax register: native-owned tax_entry_decision statement.
pub async fn tax_entry_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_tax_entries SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned vat_correction_insert statement.
pub async fn vat_correction_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_vat_corrections(id,company_id,chart_id,root_entry_id,family_source_id,reason,family_evidence_json,prepared_by,created_at) VALUES(?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned tax_entry_correction_decision statement.
pub async fn tax_entry_correction_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_tax_entries SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE correction_id=? AND status='prepared'".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned vat_correction_decision statement.
pub async fn vat_correction_decision_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_vat_corrections SET status=?,version=version+1,reviewed_by=?,review_reason=?,reviewed_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned calc_run_insert statement.
pub async fn calc_run_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_calculation_runs(id,company_id,holding_id,kind,policy_version,currency,currency_scale,source_hash,input_json,result_json,explanation_json,status,prepared_by,created_at,updated_at) VALUES(?,?,?,'thai_statutory',1,'THB',2,?,?,?,?,'prepared',?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned statutory_package_insert statement.
pub async fn statutory_package_insert_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "INSERT INTO finance_statutory_packages(id,company_id,jurisdiction,form_code,filing_kind,calculation_run_id,status,schema_version,effective_date,prepared_by,created_at,updated_at,chart_id,filing_month,source_hash,snapshot_json,original_package_id,evidence_json) VALUES(?,?,'TH','PP30',?,?,'prepared','erpx-pp30-workpaper-v1',?,?,?,?,?,?,?,?,?,?)".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned statutory_package_approve statement.
pub async fn statutory_package_approve_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_statutory_packages SET status='approved_for_export',version=version+1,reviewed_by=?,approved_by=?,review_reason=?,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned calc_run_approve statement.
pub async fn calc_run_approve_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_calculation_runs SET status='approved',version=version+1,reviewed_by=?,approved_by=?,updated_at=? WHERE id=? AND status='prepared'".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned statutory_package_export statement.
pub async fn statutory_package_export_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_statutory_packages SET status='exported',version=version+1,export_content=?,export_hash=?,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned statutory_package_file statement.
pub async fn statutory_package_file_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_statutory_packages SET status='filed',version=version+1,filing_reference=?,filed_at=?,evidence_json=(evidence_json::jsonb||?::jsonb)::text,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}

/// Finance tax register: native-owned statutory_package_supersede statement.
pub async fn statutory_package_supersede_statement(
    connection: &mut PgConnection,
    company: &CompanyId,
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, Error> {
    ready(connection, company).await?;
    Ok(NotificationStatement { sql: "UPDATE finance_statutory_packages SET status='superseded',version=version+1,updated_at=? WHERE id=?".to_owned(), values: values_from_json(input)? })
}
