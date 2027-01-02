//! Owner-owned caller-unit read plans for Projects. Generated from the retired
//! TypeScript SELECT literals with their exact positional payload; the caller
//! resolves a closed kind here and composes the returned statement inside its
//! own transaction. A caller never supplies SQL or a relation name and no
//! TypeScript SQL remains for these kinds.
//!
//! Reads carry no receipt/audit/outbox ledger: the caller runs them on the same
//! unit as the surrounding work, so they observe uncommitted effects.

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound and `bind_count` the
/// positional argument count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successor of the r44 `final-root-owner-projection-sources` member
/// projection. Both closed final-root sources now delegate to the single owner
/// renderer `selectProjectionFrom` (read-tail-r40); this crate records their
/// exact byte-identical statements.
pub const RD_FINAL_ROOT_MEMBERS: &str = "projects_rd_final_root_members";
const SQL_FINAL_ROOT_MEMBERS: &str =
    "SELECT \"project_id\",\"user_id\",\"added_by\",\"created_at\" FROM staff_project_members WHERE EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=staff_project_members.project_id AND p.company_id=?)";
const READ_FINAL_ROOT_MEMBERS: NativeReadStatement = NativeReadStatement {
    kind: RD_FINAL_ROOT_MEMBERS,
    sql: SQL_FINAL_ROOT_MEMBERS,
    bind_count: 1,
};

/// Native successor of the r44 final-root projects projection.
pub const RD_FINAL_ROOT_PROJECTS: &str = "projects_rd_final_root_projects";
const SQL_FINAL_ROOT_PROJECTS: &str =
    "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"description\",\"owner_user_id\",\"version\",\"created_at\",\"updated_at\",\"lifecycle_status\" FROM staff_projects WHERE company_id=?";
const READ_FINAL_ROOT_PROJECTS: NativeReadStatement = NativeReadStatement {
    kind: RD_FINAL_ROOT_PROJECTS,
    sql: SQL_FINAL_ROOT_PROJECTS,
    bind_count: 1,
};

/// Native successors of the static Projects task-alert, purchase and attachment
/// point reads. Each statement keeps the exact retired TypeScript literal and
/// positional bind count; locks and caller-varying fragments stay with their
/// callers.
pub const RD_TASK_ALERT_IMAGE: &str = "projects_rd_task_alert_image";
const SQL_TASK_ALERT_IMAGE: &str = "SELECT jsonb_build_object('task',to_jsonb(t),'project',(SELECT to_jsonb(p) FROM staff_projects p WHERE p.id=t.project_id AND p.company_id=t.company_id),'delegations',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM staff_task_delegations d WHERE d.task_id=t.id AND d.company_id=t.company_id),'approval',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(i),'steps',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM approval_steps s WHERE s.instance_id=i.id)) ORDER BY i.id) FROM approval_instances i WHERE i.record_type='task' AND i.record_id=t.id AND i.company_id=t.company_id),'origin',(SELECT jsonb_agg(jsonb_build_object('origin',to_jsonb(o),'post',to_jsonb(p)) ORDER BY o.post_id) FROM social_task_origins o LEFT JOIN social_posts p ON p.id=o.post_id WHERE o.task_id=t.id))::text image FROM staff_tasks t WHERE t.id=? AND t.company_id=?";
const READ_TASK_ALERT_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: RD_TASK_ALERT_IMAGE,
    sql: SQL_TASK_ALERT_IMAGE,
    bind_count: 2,
};

/// Native successor of the scheduled task alert authority read retired from
/// `scheduled-tasks.ts`; six binds in assignment-version/task order.
pub const RD_TASK_ALERT_AUTHORITY: &str = "projects_rd_task_alert_authority";
const SQL_TASK_ALERT_AUTHORITY: &str = r#"SELECT EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_alert_viewer.now_ms AND sd.expires_at>project_alert_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=t.id AND project_task_record.company_id=t.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_alert_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_alert_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_alert_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_alert_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_alert_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_alert_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_alert_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_alert_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_alert_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_alert_viewer.now_ms AND a.valid_until>project_alert_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_alert_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) allowed FROM staff_tasks t CROSS JOIN (SELECT SELECT g.id assignment_id,g.user_id,g.role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms FROM assignments g WHERE g.id=? AND g.user_id=? AND g.company_id=? AND g.version=?) project_alert_viewer WHERE t.id=? AND t.company_id=? AND iam_assignment_active(project_alert_viewer.assignment_id,project_alert_viewer.now_ms) AND iam_principal_active(project_alert_viewer.user_id,t.company_id,project_alert_viewer.now_ms) AND iam_role_allows(project_alert_viewer.role,t.company_id,'records.read') AND TRUE AND TRUE"#;
const READ_TASK_ALERT_AUTHORITY: NativeReadStatement = NativeReadStatement { kind: RD_TASK_ALERT_AUTHORITY, sql: SQL_TASK_ALERT_AUTHORITY, bind_count: 6 };

pub const RD_ALERT_RECIPIENT_ASSIGNMENTS: &str = "projects_rd_alert_recipient_assignments";
const SQL_ALERT_RECIPIENT_ASSIGNMENTS: &str = "SELECT id,version FROM assignments WHERE user_id=? AND company_id=? AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(role,company_id,'records.read') ORDER BY id";
const READ_ALERT_RECIPIENT_ASSIGNMENTS: NativeReadStatement = NativeReadStatement {
    kind: RD_ALERT_RECIPIENT_ASSIGNMENTS,
    sql: SQL_ALERT_RECIPIENT_ASSIGNMENTS,
    bind_count: 2,
};

pub const RD_PURCHASE_SOURCE: &str = "projects_rd_purchase_source";
const SQL_PURCHASE_SOURCE: &str = "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.owner_user_id FROM staff_projects p\n WHERE p.id=? AND p.company_id=?\n AND (NOT ?::boolean OR p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))";
const READ_PURCHASE_SOURCE: NativeReadStatement = NativeReadStatement {
    kind: RD_PURCHASE_SOURCE,
    sql: SQL_PURCHASE_SOURCE,
    bind_count: 5,
};

pub const RD_COMMAND_RECEIPT_OPERATION: &str = "projects_rd_command_receipt_operation";
const SQL_COMMAND_RECEIPT_OPERATION: &str = "SELECT operation FROM command_receipts WHERE command_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const READ_COMMAND_RECEIPT_OPERATION: NativeReadStatement = NativeReadStatement {
    kind: RD_COMMAND_RECEIPT_OPERATION,
    sql: SQL_COMMAND_RECEIPT_OPERATION,
    bind_count: 3,
};

pub const RD_PROJECT_MEMBER_ROWS: &str = "projects_rd_project_member_rows";
const SQL_PROJECT_MEMBER_ROWS: &str = "SELECT user_id FROM staff_project_members WHERE project_id=? AND EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=staff_project_members.project_id AND p.company_id=?) ORDER BY user_id";
const READ_PROJECT_MEMBER_ROWS: NativeReadStatement = NativeReadStatement {
    kind: RD_PROJECT_MEMBER_ROWS,
    sql: SQL_PROJECT_MEMBER_ROWS,
    bind_count: 2,
};

pub const RD_TASK_IMAGE: &str = "projects_rd_task_image";
const SQL_TASK_IMAGE: &str = "SELECT (to_jsonb(t)-'updated_at')::text image FROM staff_tasks t WHERE id=? AND company_id=?";
const READ_TASK_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: RD_TASK_IMAGE,
    sql: SQL_TASK_IMAGE,
    bind_count: 2,
};

pub const RD_ATTACHMENT_PROJECT_DESCRIPTOR: &str = "projects_rd_attachment_project_descriptor";
const SQL_ATTACHMENT_PROJECT_DESCRIPTOR: &str = "SELECT company_id,branch_id AS branch_id,department_id AS department_id,version AS version FROM staff_projects WHERE id=? AND company_id=?";
const READ_ATTACHMENT_PROJECT_DESCRIPTOR: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_PROJECT_DESCRIPTOR,
    sql: SQL_ATTACHMENT_PROJECT_DESCRIPTOR,
    bind_count: 2,
};

pub const RD_ATTACHMENT_PROJECT_OWNER: &str = "projects_rd_attachment_project_owner";
const SQL_ATTACHMENT_PROJECT_OWNER: &str = "SELECT p.company_id,p.branch_id,p.department_id,p.version,p.lifecycle_status,\n      CASE WHEN iam_same_person(p.owner_user_id,?,p.company_id) THEN 1 ELSE 0 END is_owner\n      FROM staff_projects p WHERE p.id=? AND p.company_id=? AND\n      (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))";
const READ_ATTACHMENT_PROJECT_OWNER: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_PROJECT_OWNER,
    sql: SQL_ATTACHMENT_PROJECT_OWNER,
    bind_count: 5,
};

pub const RD_COLLABORATION_HOME_PROJECTS: &str = "projects_rd_collaboration_home_projects";
const SQL_COLLABORATION_HOME_PROJECTS: &str = "SELECT p.id,p.title FROM staff_projects p WHERE p.company_id=?\n      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))\n      ORDER BY p.title,p.id LIMIT 100";
const READ_COLLABORATION_HOME_PROJECTS: NativeReadStatement = NativeReadStatement {
    kind: RD_COLLABORATION_HOME_PROJECTS,
    sql: SQL_COLLABORATION_HOME_PROJECTS,
    bind_count: 3,
};

pub const RD_ASSIGNMENT_VERSION: &str = "projects_rd_assignment_version";
const SQL_ASSIGNMENT_VERSION: &str =
    "SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=?";
const READ_ASSIGNMENT_VERSION: NativeReadStatement = NativeReadStatement {
    kind: RD_ASSIGNMENT_VERSION,
    sql: SQL_ASSIGNMENT_VERSION,
    bind_count: 4,
};

pub const RD_TASK_PROJECT_ID: &str = "projects_rd_task_project_id";
const SQL_TASK_PROJECT_ID: &str =
    "SELECT project_id FROM staff_tasks WHERE id=? AND company_id=?";
const READ_TASK_PROJECT_ID: NativeReadStatement = NativeReadStatement {
    kind: RD_TASK_PROJECT_ID,
    sql: SQL_TASK_PROJECT_ID,
    bind_count: 2,
};

/// Native successors of the fixed Projects purchase-target, assignment
/// authority and native-source identity reads. The permission literal in the
/// two authority statements is a positional bind now (the only SQL change);
/// every relation, predicate, alias, whitespace byte and bind order is the
/// retired TypeScript literal's.
pub const RD_PURCHASE_TARGET_MILESTONE: &str = "projects_rd_purchase_target_milestone";
const SQL_RD_PURCHASE_TARGET_MILESTONE: &str = "SELECT id,company_id,project_id FROM staff_project_milestones WHERE company_id=? AND id=?";
const READ_RD_PURCHASE_TARGET_MILESTONE: NativeReadStatement = NativeReadStatement { kind: RD_PURCHASE_TARGET_MILESTONE, sql: SQL_RD_PURCHASE_TARGET_MILESTONE, bind_count: 2 };

pub const RD_PURCHASE_TARGET_WORK_LOG: &str = "projects_rd_purchase_target_work_log";
const SQL_RD_PURCHASE_TARGET_WORK_LOG: &str = "SELECT id,company_id,project_id,user_id FROM staff_project_work_logs WHERE company_id=? AND id=?";
const READ_RD_PURCHASE_TARGET_WORK_LOG: NativeReadStatement = NativeReadStatement { kind: RD_PURCHASE_TARGET_WORK_LOG, sql: SQL_RD_PURCHASE_TARGET_WORK_LOG, bind_count: 2 };

pub const RD_PURCHASE_TARGET_WORK_DATE: &str = "projects_rd_purchase_target_work_date";
const SQL_RD_PURCHASE_TARGET_WORK_DATE: &str = "SELECT id,company_id,project_id,user_id FROM staff_project_work_logs WHERE company_id=? AND project_id=? AND work_date=? AND iam_same_person(user_id,?,company_id)";
const READ_RD_PURCHASE_TARGET_WORK_DATE: NativeReadStatement = NativeReadStatement { kind: RD_PURCHASE_TARGET_WORK_DATE, sql: SQL_RD_PURCHASE_TARGET_WORK_DATE, bind_count: 4 };

pub const RD_PURCHASE_TARGET_ALLOCATION: &str = "projects_rd_purchase_target_allocation";
const SQL_RD_PURCHASE_TARGET_ALLOCATION: &str = "SELECT id,company_id,project_id,journal_line_id,created_by FROM staff_project_cost_allocations WHERE company_id=? AND id=?";
const READ_RD_PURCHASE_TARGET_ALLOCATION: NativeReadStatement = NativeReadStatement { kind: RD_PURCHASE_TARGET_ALLOCATION, sql: SQL_RD_PURCHASE_TARGET_ALLOCATION, bind_count: 2 };

pub const RD_PURCHASE_TARGET_COST_LINE: &str = "projects_rd_purchase_target_cost_line";
const SQL_RD_PURCHASE_TARGET_COST_LINE: &str = "SELECT id,company_id,project_id,journal_line_id,created_by FROM staff_project_cost_allocations WHERE company_id=? AND project_id=? AND journal_line_id=?";
const READ_RD_PURCHASE_TARGET_COST_LINE: NativeReadStatement = NativeReadStatement { kind: RD_PURCHASE_TARGET_COST_LINE, sql: SQL_RD_PURCHASE_TARGET_COST_LINE, bind_count: 3 };

pub const RD_PURCHASE_TARGET_HANDOFF: &str = "projects_rd_purchase_target_handoff";
const SQL_RD_PURCHASE_TARGET_HANDOFF: &str = "SELECT id,company_id,project_id,source_project_version,recipient_id,prepared_by FROM staff_project_handoffs WHERE company_id=? AND id=?";
const READ_RD_PURCHASE_TARGET_HANDOFF: NativeReadStatement = NativeReadStatement { kind: RD_PURCHASE_TARGET_HANDOFF, sql: SQL_RD_PURCHASE_TARGET_HANDOFF, bind_count: 2 };

pub const RD_PURCHASE_ASSIGNMENT_AUTHORITY: &str = "projects_rd_purchase_assignment_authority";
const SQL_RD_PURCHASE_ASSIGNMENT_AUTHORITY: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,?)\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_scope.department_id)) allowed FROM\n (SELECT ?::text company_id,?::text branch_id,?::text department_id) project_scope";
const READ_RD_PURCHASE_ASSIGNMENT_AUTHORITY: NativeReadStatement = NativeReadStatement { kind: RD_PURCHASE_ASSIGNMENT_AUTHORITY, sql: SQL_RD_PURCHASE_ASSIGNMENT_AUTHORITY, bind_count: 7 };

pub const RD_METRIC_ASSIGNMENT_AUTHORITY: &str = "projects_rd_metric_assignment_authority";
const SQL_RD_METRIC_ASSIGNMENT_AUTHORITY: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,?)\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) project_metric_scope";
const READ_RD_METRIC_ASSIGNMENT_AUTHORITY: NativeReadStatement = NativeReadStatement { kind: RD_METRIC_ASSIGNMENT_AUTHORITY, sql: SQL_RD_METRIC_ASSIGNMENT_AUTHORITY, bind_count: 7 };

pub const RD_TASK_SOURCE: &str = "projects_rd_task_source";
const SQL_RD_TASK_SOURCE: &str = "SELECT id,company_id,branch_id,department_id,creator_user_id,assignee_user_id,project_id,template_id,schedule_id,state,version FROM staff_tasks WHERE id=? AND company_id=?";
const READ_RD_TASK_SOURCE: NativeReadStatement = NativeReadStatement { kind: RD_TASK_SOURCE, sql: SQL_RD_TASK_SOURCE, bind_count: 2 };

pub const RD_NATIVE_SOURCE_IDENTITY: &str = "projects_rd_native_source_identity";
const SQL_RD_NATIVE_SOURCE_IDENTITY: &str = "SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects\n UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones\n UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs\n UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations\n UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs\n UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native WHERE id=? AND company_id=?";
const READ_RD_NATIVE_SOURCE_IDENTITY: NativeReadStatement = NativeReadStatement { kind: RD_NATIVE_SOURCE_IDENTITY, sql: SQL_RD_NATIVE_SOURCE_IDENTITY, bind_count: 2 };

/// Native successor of the strict optional-project reference readiness read
/// retired from `optional-project-options.ts`; the scheduled-feature
/// predicates for `projects` and `operations` render as `TRUE` outside
/// production, and the single company bind is the scope projection's.
pub const RD_OPTIONAL_PROJECT_REFERENCE: &str = "projects_rd_optional_project_reference";
const SQL_RD_OPTIONAL_PROJECT_REFERENCE: &str = "SELECT (TRUE AND TRUE) allowed FROM (SELECT ?::text company_id) project_reference";
const READ_RD_OPTIONAL_PROJECT_REFERENCE: NativeReadStatement = NativeReadStatement { kind: RD_OPTIONAL_PROJECT_REFERENCE, sql: SQL_RD_OPTIONAL_PROJECT_REFERENCE, bind_count: 1 };

/// Native successor of the Projects task product-entry record read retired
/// from `product-entry.ts` (`projectTaskProductRecord`); nine binds in
/// assignment/scope/task order (assignmentId, userId, role, companyId,
/// assignmentVersion, branchId, departmentId, target id, companyId). The
/// scheduled-feature predicates for `projects` and `operations` render as
/// `TRUE` outside production.
pub const RD_TASK_PRODUCT_ENTRY: &str = "projects_rd_task_product_entry";
const SQL_RD_TASK_PRODUCT_ENTRY: &str = r#"WITH project_entry_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms),
  project_entry_viewer AS MATERIALIZED (SELECT g.id assignment_id,g.user_id,g.role,clock.now_ms FROM assignments g CROSS JOIN project_entry_clock clock
  WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=? AND g.version=?
  AND iam_assignment_active(g.id,clock.now_ms) AND iam_principal_active(g.user_id,g.company_id,clock.now_ms)
  AND iam_role_allows(g.role,g.company_id,'records.read')
  AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=? OR g.scope_kind='department' AND g.scope_node_id=?))
  SELECT t.title,t.state status FROM staff_tasks t JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id CROSS JOIN project_entry_viewer
  WHERE t.id=? AND t.company_id=? AND EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_entry_viewer.now_ms AND sd.expires_at>project_entry_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=t.id AND project_task_record.company_id=t.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_entry_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_entry_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_entry_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_entry_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_entry_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_entry_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_entry_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_entry_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_entry_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_entry_viewer.now_ms AND a.valid_until>project_entry_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_entry_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    )))))))))
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=t.company_id AND starts_at<=project_entry_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=t.company_id AND retained_at<=project_entry_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=t.company_id AND starts_at<=project_entry_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=t.company_id AND retained_at<=project_entry_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
  AND TRUE AND TRUE"#;
const READ_RD_TASK_PRODUCT_ENTRY: NativeReadStatement = NativeReadStatement { kind: RD_TASK_PRODUCT_ENTRY, sql: SQL_RD_TASK_PRODUCT_ENTRY, bind_count: 9 };

/// Native successor of the workspace-record Projects source visibility read
/// retired from `record-purchases.ts` (`requireProjectWorkspaceRecordRead`);
/// seven binds in viewer/id-company order (userId, assignmentId, role,
/// branchId, departmentId, target id, companyId). The `records.read` and
/// `finance.read` permission predicates render as `TRUE` for an actor holding
/// both; the SQL assignment checks retain the corresponding
/// `iam_role_allows` gates.
pub const RD_RECORD_SOURCE_VISIBILITY: &str = "projects_rd_record_source_visibility";
const SQL_RD_RECORD_SOURCE_VISIBILITY: &str = r#"SELECT EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects
 UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones
 UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs
 UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations
 UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs
 UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN project_source_viewer
 WHERE native.id=record.id AND native.company_id=record.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=project_source_viewer.assignment_id AND g.user_id=project_source_viewer.user_id AND g.role=project_source_viewer.role AND g.company_id=native.company_id
 AND iam_assignment_active(g.id,project_source_viewer.now_ms) AND iam_principal_active(g.user_id,g.company_id,project_source_viewer.now_ms) AND iam_role_allows(g.role,g.company_id,'records.read')
 AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_source_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_source_viewer.department_id)) AND ((native.capability='projects.wbs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.tasks' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.time' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.costs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1))))) OR (native.capability='projects.handover' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))))
 AND CASE WHEN native.kind='task' THEN EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_source_viewer.now_ms AND sd.expires_at>project_source_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=native.id AND project_task_record.company_id=native.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_source_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_source_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_source_viewer.now_ms AND a.valid_until>project_source_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_source_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) ELSE (p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))
 AND (native.kind<>'work_log' OR iam_same_person(p.owner_user_id,project_source_viewer.user_id,p.company_id) OR iam_same_person(native.source_user_id,project_source_viewer.user_id,p.company_id))
 AND (native.kind<>'allocation' OR TRUE AND iam_role_allows(project_source_viewer.role,p.company_id,'finance.read') AND (project_source_viewer.branch_id IS NULL OR p.branch_id=project_source_viewer.branch_id) AND (project_source_viewer.department_id IS NULL OR p.department_id=project_source_viewer.department_id)) END) allowed FROM (SELECT ?::text id,?::text company_id) record"#;
const READ_RD_RECORD_SOURCE_VISIBILITY: NativeReadStatement = NativeReadStatement { kind: RD_RECORD_SOURCE_VISIBILITY, sql: SQL_RD_RECORD_SOURCE_VISIBILITY, bind_count: 7 };

/// Native successor of the Projects package-obligations fact read retired
/// from `package-obligations.ts` (`projectPackageObligations`); two binds in
/// scope order (companyId, isBase where isBase is `packageId==='projects'`).
pub const RD_PACKAGE_OBLIGATIONS: &str = "projects_rd_package_obligations";
const SQL_RD_PACKAGE_OBLIGATIONS: &str = r#"WITH scope AS(SELECT ?::text company_id,?::boolean is_base),
  projects AS MATERIALIZED(SELECT p.* FROM staff_projects p,scope WHERE p.company_id=scope.company_id),
  accepted AS MATERIALIZED(SELECT h.* FROM staff_project_handoffs h JOIN projects p ON p.id=h.project_id AND p.company_id=h.company_id
  WHERE h.status='accepted' AND h.prepared_by<>h.decided_by AND EXISTS
  (SELECT 1 FROM staff_project_package_events event JOIN command_receipts command ON event.id='project-package-event-'||command.command_id
  WHERE event.company_id=h.company_id AND event.project_id=h.project_id AND event.action='accept-handoff'
  AND event.snapshot_json->>'handoffId'=h.id AND event.snapshot_json->>'snapshotSha256'=h.snapshot_sha256
  AND event.actor_id=h.decided_by AND command.actor_id=h.decided_by AND command.operation='project.structure.accept-handoff'
  AND command.record_id=h.project_id AND command.authority_json::jsonb->>'companyId'=h.company_id
  AND command.result_json::jsonb->>'handoffId'=h.id AND command.result_json::jsonb->>'snapshotSha256'=h.snapshot_sha256
  AND command.result_json::jsonb->>'status'='completed' AND (command.result_json::jsonb->>'version')::bigint<=p.version))
  SELECT 'project' kind,p.id,p.version,p.lifecycle_status state,
  p.lifecycle_status<>'completed' OR NOT EXISTS(SELECT 1 FROM accepted h WHERE h.project_id=p.id) pending FROM projects p,scope WHERE scope.is_base
  UNION ALL SELECT 'milestone',m.id,m.version,m.state,
 p.id IS NULL OR m.state NOT IN ('completed','cancelled') OR NOT EXISTS
 (SELECT 1 FROM staff_project_milestone_events event WHERE event.milestone_id=m.id AND event.milestone_version=m.version AND event.action=m.state)
 FROM staff_project_milestones m CROSS JOIN scope LEFT JOIN projects p ON p.id=m.project_id WHERE scope.is_base AND m.company_id=scope.company_id
 UNION ALL SELECT 'task',t.id,t.version,t.state,p.id IS NULL OR t.state NOT IN ('completed','cancelled')
 OR (t.state='completed' AND NOT EXISTS(SELECT 1 FROM staff_project_task_packages binding JOIN staff_project_milestones m ON m.id=binding.milestone_id
 WHERE binding.task_id=t.id AND binding.company_id=t.company_id AND binding.project_id=t.project_id AND m.project_id=t.project_id AND m.company_id=t.company_id))
 FROM (SELECT * FROM staff_tasks) t CROSS JOIN scope LEFT JOIN projects p ON p.id=t.project_id WHERE scope.is_base AND t.company_id=scope.company_id AND t.project_id IS NOT NULL
 UNION ALL SELECT 'routine-template',t.id,t.version,CASE WHEN t.published=1 THEN 'published' ELSE 'draft' END,p.id IS NULL OR t.published=1
 FROM (SELECT * FROM routine_templates) t CROSS JOIN scope LEFT JOIN projects p ON p.id=t.project_id WHERE scope.is_base AND t.company_id=scope.company_id AND t.project_id IS NOT NULL
 UNION ALL SELECT 'routine-schedule',s.id,s.version,s.state,p.id IS NULL OR s.state='active' OR s.company_id IS DISTINCT FROM t.company_id
 FROM (SELECT * FROM routine_schedules) s JOIN (SELECT * FROM routine_templates) t ON t.id=s.template_id CROSS JOIN scope LEFT JOIN projects p ON p.id=t.project_id
 WHERE scope.is_base AND s.company_id=scope.company_id AND t.project_id IS NOT NULL
  UNION ALL SELECT 'work-log',l.id,l.version,l.state,p.id IS NULL OR l.state='submitted' OR NOT EXISTS
 (SELECT 1 FROM staff_project_work_log_events event JOIN command_receipts command ON command.record_id=l.id
 AND command.operation='project.actual-time.'||CASE WHEN l.state='approved' THEN 'approve' ELSE 'reject' END
 AND command.actor_id=event.actor_id AND command.authority_json::jsonb->>'companyId'=l.company_id
 AND command.result_json::jsonb->>'id'=l.id AND command.result_json::jsonb->>'version'=l.version::text
 AND command.result_json::jsonb->>'state'=l.state WHERE event.work_log_id=l.id AND event.work_log_version=l.version AND event.action=l.state)
 OR (l.state='approved' AND NOT EXISTS(SELECT 1 FROM staff_project_package_actuals actual WHERE actual.source_kind='work_log' AND actual.source_id=l.id
 AND actual.source_version=l.version AND actual.company_id=l.company_id AND actual.project_id=l.project_id AND actual.minutes=l.minutes))
 FROM staff_project_work_logs l CROSS JOIN scope LEFT JOIN projects p ON p.id=l.project_id WHERE scope.is_base AND l.company_id=scope.company_id
  UNION ALL SELECT 'cost-allocation',c.id,c.version,c.state,p.id IS NULL OR c.state='draft' OR NOT EXISTS
 (SELECT 1 FROM staff_project_cost_allocation_events event JOIN command_receipts command ON command.record_id=c.id
 AND command.operation='project.cost-allocation.'||CASE WHEN c.state='approved' THEN 'approve' ELSE 'reject' END
 AND command.actor_id=event.actor_id AND command.authority_json::jsonb->>'companyId'=c.company_id
 AND command.result_json::jsonb->>'id'=c.id AND command.result_json::jsonb->>'version'=c.version::text
 AND command.result_json::jsonb->>'state'=c.state WHERE event.allocation_id=c.id AND event.allocation_version=c.version AND event.action=c.state)
 OR (scope.is_base AND c.state='approved' AND NOT EXISTS(SELECT 1 FROM staff_project_package_actuals actual WHERE actual.source_kind='cost_allocation'
 AND actual.source_id=c.id AND actual.source_version=c.version AND actual.company_id=c.company_id AND actual.project_id=c.project_id AND actual.amount_minor=c.amount_minor))
 FROM staff_project_cost_allocations c CROSS JOIN scope LEFT JOIN projects p ON p.id=c.project_id WHERE c.company_id=scope.company_id
  UNION ALL SELECT 'package-actual',a.id,a.source_version,a.source_kind,p.id IS NULL OR m.id IS NULL OR m.project_id<>a.project_id OR m.company_id<>a.company_id
  OR (a.source_kind='work_log' AND NOT EXISTS(SELECT 1 FROM staff_project_work_logs l WHERE l.id=a.source_id AND l.project_id=a.project_id AND l.company_id=a.company_id AND l.version=a.source_version AND l.state='approved' AND l.minutes=a.minutes))
  OR (a.source_kind='cost_allocation' AND NOT EXISTS(SELECT 1 FROM staff_project_cost_allocations c WHERE c.id=a.source_id AND c.project_id=a.project_id AND c.company_id=a.company_id AND c.version=a.source_version AND c.state='approved' AND c.amount_minor=a.amount_minor))
  FROM staff_project_package_actuals a CROSS JOIN scope LEFT JOIN projects p ON p.id=a.project_id LEFT JOIN staff_project_milestones m ON m.id=a.milestone_id
  WHERE a.company_id=scope.company_id AND (scope.is_base OR a.source_kind='cost_allocation')
  UNION ALL SELECT 'handoff',h.id,h.version,h.status,p.id IS NULL OR h.status='pending' OR (h.status='accepted' AND NOT EXISTS(SELECT 1 FROM accepted proof WHERE proof.id=h.id))
  FROM staff_project_handoffs h CROSS JOIN scope LEFT JOIN projects p ON p.id=h.project_id WHERE scope.is_base AND h.company_id=scope.company_id
  ORDER BY kind,id"#;
const READ_RD_PACKAGE_OBLIGATIONS: NativeReadStatement = NativeReadStatement { kind: RD_PACKAGE_OBLIGATIONS, sql: SQL_RD_PACKAGE_OBLIGATIONS, bind_count: 2 };

/// Native successors of the two People evaluation project reads retired from
/// `people-evaluation-facts.ts` (`peopleSourceImage` / `peopleSourceRows`).
/// Census (`.scratch/dev/render/projects-people-evaluation-census.ts`):
/// unenforced mode (`disabled`/`shadow`, scope `TRUE`, no scope binds) is one
/// variant per site; enforced mode is four `visibleSource` variants keyed by
/// `hasPermission(actor,'records.read')` x `hasPermission(actor,'finance.read')`
/// (TRUE/FALSE literals), five distinct statements per site. Binds keep the
/// retired order: image is scope args (userId, assignmentId, role, branchId,
/// departmentId) then companyId x2 (2 / 7 binds); rows is companyId, userId,
/// sourceId x2, branchId x2, departmentId x2 then the scope args (8 / 13).
pub const RD_PEOPLE_EVALUATION_PROJECT_IMAGE_OPEN: &str = "projects_rd_people_evaluation_project_image_open";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_OPEN: &str = r#"SELECT jsonb_build_object('projects',(SELECT jsonb_agg(to_jsonb(evaluation_project)||jsonb_build_object('visible',TRUE) ORDER BY evaluation_project.id) FROM staff_projects evaluation_project WHERE evaluation_project.company_id=?),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.project_id,m.user_id) FROM staff_project_members m JOIN staff_projects p ON p.id=m.project_id WHERE p.company_id=?))::text image"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_IMAGE_OPEN, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_OPEN, bind_count: 2 };

pub const RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS_FINANCE: &str = "projects_rd_people_evaluation_project_image_records_finance";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS_FINANCE: &str = r#"SELECT jsonb_build_object('projects',(SELECT jsonb_agg(to_jsonb(evaluation_project)||jsonb_build_object('visible',EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects
 UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones
 UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs
 UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations
 UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs
 UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN project_source_viewer
 WHERE native.kind='project' AND native.id=evaluation_project.id AND native.company_id=evaluation_project.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=project_source_viewer.assignment_id AND g.user_id=project_source_viewer.user_id AND g.role=project_source_viewer.role AND g.company_id=native.company_id
 AND iam_assignment_active(g.id,project_source_viewer.now_ms) AND iam_principal_active(g.user_id,g.company_id,project_source_viewer.now_ms) AND iam_role_allows(g.role,g.company_id,'records.read')
 AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_source_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_source_viewer.department_id)) AND ((native.capability='projects.wbs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.tasks' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.time' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.costs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1))))) OR (native.capability='projects.handover' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))))
 AND CASE WHEN native.kind='task' THEN EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_source_viewer.now_ms AND sd.expires_at>project_source_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=native.id AND project_task_record.company_id=native.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_source_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_source_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_source_viewer.now_ms AND a.valid_until>project_source_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_source_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) ELSE (p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))
 AND (native.kind<>'work_log' OR iam_same_person(p.owner_user_id,project_source_viewer.user_id,p.company_id) OR iam_same_person(native.source_user_id,project_source_viewer.user_id,p.company_id))
 AND (native.kind<>'allocation' OR TRUE AND iam_role_allows(project_source_viewer.role,p.company_id,'finance.read') AND (project_source_viewer.branch_id IS NULL OR p.branch_id=project_source_viewer.branch_id) AND (project_source_viewer.department_id IS NULL OR p.department_id=project_source_viewer.department_id)) END)) ORDER BY evaluation_project.id) FROM staff_projects evaluation_project WHERE evaluation_project.company_id=?),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.project_id,m.user_id) FROM staff_project_members m JOIN staff_projects p ON p.id=m.project_id WHERE p.company_id=?))::text image"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS_FINANCE: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS_FINANCE, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS_FINANCE, bind_count: 7 };

pub const RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS: &str = "projects_rd_people_evaluation_project_image_records";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS: &str = r#"SELECT jsonb_build_object('projects',(SELECT jsonb_agg(to_jsonb(evaluation_project)||jsonb_build_object('visible',EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects
 UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones
 UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs
 UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations
 UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs
 UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN project_source_viewer
 WHERE native.kind='project' AND native.id=evaluation_project.id AND native.company_id=evaluation_project.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=project_source_viewer.assignment_id AND g.user_id=project_source_viewer.user_id AND g.role=project_source_viewer.role AND g.company_id=native.company_id
 AND iam_assignment_active(g.id,project_source_viewer.now_ms) AND iam_principal_active(g.user_id,g.company_id,project_source_viewer.now_ms) AND iam_role_allows(g.role,g.company_id,'records.read')
 AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_source_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_source_viewer.department_id)) AND ((native.capability='projects.wbs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.tasks' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.time' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.costs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1))))) OR (native.capability='projects.handover' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))))
 AND CASE WHEN native.kind='task' THEN EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_source_viewer.now_ms AND sd.expires_at>project_source_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=native.id AND project_task_record.company_id=native.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_source_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_source_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_source_viewer.now_ms AND a.valid_until>project_source_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_source_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) ELSE (p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))
 AND (native.kind<>'work_log' OR iam_same_person(p.owner_user_id,project_source_viewer.user_id,p.company_id) OR iam_same_person(native.source_user_id,project_source_viewer.user_id,p.company_id))
 AND (native.kind<>'allocation' OR FALSE AND iam_role_allows(project_source_viewer.role,p.company_id,'finance.read') AND (project_source_viewer.branch_id IS NULL OR p.branch_id=project_source_viewer.branch_id) AND (project_source_viewer.department_id IS NULL OR p.department_id=project_source_viewer.department_id)) END)) ORDER BY evaluation_project.id) FROM staff_projects evaluation_project WHERE evaluation_project.company_id=?),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.project_id,m.user_id) FROM staff_project_members m JOIN staff_projects p ON p.id=m.project_id WHERE p.company_id=?))::text image"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS, bind_count: 7 };

pub const RD_PEOPLE_EVALUATION_PROJECT_IMAGE_FINANCE: &str = "projects_rd_people_evaluation_project_image_finance";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_FINANCE: &str = r#"SELECT jsonb_build_object('projects',(SELECT jsonb_agg(to_jsonb(evaluation_project)||jsonb_build_object('visible',EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects
 UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones
 UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs
 UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations
 UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs
 UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN project_source_viewer
 WHERE native.kind='project' AND native.id=evaluation_project.id AND native.company_id=evaluation_project.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=project_source_viewer.assignment_id AND g.user_id=project_source_viewer.user_id AND g.role=project_source_viewer.role AND g.company_id=native.company_id
 AND iam_assignment_active(g.id,project_source_viewer.now_ms) AND iam_principal_active(g.user_id,g.company_id,project_source_viewer.now_ms) AND iam_role_allows(g.role,g.company_id,'records.read')
 AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_source_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_source_viewer.department_id)) AND ((native.capability='projects.wbs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.tasks' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.time' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.costs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1))))) OR (native.capability='projects.handover' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))))
 AND CASE WHEN native.kind='task' THEN EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_source_viewer.now_ms AND sd.expires_at>project_source_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=native.id AND project_task_record.company_id=native.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_source_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_source_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_source_viewer.now_ms AND a.valid_until>project_source_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_source_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) ELSE (p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))
 AND (native.kind<>'work_log' OR iam_same_person(p.owner_user_id,project_source_viewer.user_id,p.company_id) OR iam_same_person(native.source_user_id,project_source_viewer.user_id,p.company_id))
 AND (native.kind<>'allocation' OR TRUE AND iam_role_allows(project_source_viewer.role,p.company_id,'finance.read') AND (project_source_viewer.branch_id IS NULL OR p.branch_id=project_source_viewer.branch_id) AND (project_source_viewer.department_id IS NULL OR p.department_id=project_source_viewer.department_id)) END)) ORDER BY evaluation_project.id) FROM staff_projects evaluation_project WHERE evaluation_project.company_id=?),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.project_id,m.user_id) FROM staff_project_members m JOIN staff_projects p ON p.id=m.project_id WHERE p.company_id=?))::text image"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_FINANCE: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_IMAGE_FINANCE, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_FINANCE, bind_count: 7 };

pub const RD_PEOPLE_EVALUATION_PROJECT_IMAGE_NONE: &str = "projects_rd_people_evaluation_project_image_none";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_NONE: &str = r#"SELECT jsonb_build_object('projects',(SELECT jsonb_agg(to_jsonb(evaluation_project)||jsonb_build_object('visible',EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects
 UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones
 UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs
 UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations
 UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs
 UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN project_source_viewer
 WHERE native.kind='project' AND native.id=evaluation_project.id AND native.company_id=evaluation_project.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=project_source_viewer.assignment_id AND g.user_id=project_source_viewer.user_id AND g.role=project_source_viewer.role AND g.company_id=native.company_id
 AND iam_assignment_active(g.id,project_source_viewer.now_ms) AND iam_principal_active(g.user_id,g.company_id,project_source_viewer.now_ms) AND iam_role_allows(g.role,g.company_id,'records.read')
 AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_source_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_source_viewer.department_id)) AND ((native.capability='projects.wbs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.tasks' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.time' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.costs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1))))) OR (native.capability='projects.handover' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))))
 AND CASE WHEN native.kind='task' THEN EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_source_viewer.now_ms AND sd.expires_at>project_source_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=native.id AND project_task_record.company_id=native.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_source_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_source_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_source_viewer.now_ms AND a.valid_until>project_source_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_source_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) ELSE (p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))
 AND (native.kind<>'work_log' OR iam_same_person(p.owner_user_id,project_source_viewer.user_id,p.company_id) OR iam_same_person(native.source_user_id,project_source_viewer.user_id,p.company_id))
 AND (native.kind<>'allocation' OR FALSE AND iam_role_allows(project_source_viewer.role,p.company_id,'finance.read') AND (project_source_viewer.branch_id IS NULL OR p.branch_id=project_source_viewer.branch_id) AND (project_source_viewer.department_id IS NULL OR p.department_id=project_source_viewer.department_id)) END)) ORDER BY evaluation_project.id) FROM staff_projects evaluation_project WHERE evaluation_project.company_id=?),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.project_id,m.user_id) FROM staff_project_members m JOIN staff_projects p ON p.id=m.project_id WHERE p.company_id=?))::text image"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_NONE: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_IMAGE_NONE, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_NONE, bind_count: 7 };

pub const RD_PEOPLE_EVALUATION_PROJECT_ROWS_OPEN: &str = "projects_rd_people_evaluation_project_rows_open";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_OPEN: &str = r#"SELECT evaluation_project.id,evaluation_project.title,evaluation_project.version,evaluation_project.updated_at FROM staff_projects evaluation_project JOIN staff_project_members m ON m.project_id=evaluation_project.id WHERE evaluation_project.company_id=? AND m.user_id=? AND (?::text IS NULL OR evaluation_project.id=?) AND (?::text IS NULL OR evaluation_project.branch_id=?) AND (?::text IS NULL OR evaluation_project.department_id=?) AND TRUE ORDER BY evaluation_project.updated_at DESC LIMIT 100"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_ROWS_OPEN, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_OPEN, bind_count: 8 };

pub const RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS_FINANCE: &str = "projects_rd_people_evaluation_project_rows_records_finance";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS_FINANCE: &str = r#"SELECT evaluation_project.id,evaluation_project.title,evaluation_project.version,evaluation_project.updated_at FROM staff_projects evaluation_project JOIN staff_project_members m ON m.project_id=evaluation_project.id WHERE evaluation_project.company_id=? AND m.user_id=? AND (?::text IS NULL OR evaluation_project.id=?) AND (?::text IS NULL OR evaluation_project.branch_id=?) AND (?::text IS NULL OR evaluation_project.department_id=?) AND EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects
 UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones
 UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs
 UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations
 UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs
 UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN project_source_viewer
 WHERE native.kind='project' AND native.id=evaluation_project.id AND native.company_id=evaluation_project.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=project_source_viewer.assignment_id AND g.user_id=project_source_viewer.user_id AND g.role=project_source_viewer.role AND g.company_id=native.company_id
 AND iam_assignment_active(g.id,project_source_viewer.now_ms) AND iam_principal_active(g.user_id,g.company_id,project_source_viewer.now_ms) AND iam_role_allows(g.role,g.company_id,'records.read')
 AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_source_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_source_viewer.department_id)) AND ((native.capability='projects.wbs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.tasks' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.time' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.costs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1))))) OR (native.capability='projects.handover' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))))
 AND CASE WHEN native.kind='task' THEN EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_source_viewer.now_ms AND sd.expires_at>project_source_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=native.id AND project_task_record.company_id=native.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_source_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_source_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_source_viewer.now_ms AND a.valid_until>project_source_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_source_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) ELSE (p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))
 AND (native.kind<>'work_log' OR iam_same_person(p.owner_user_id,project_source_viewer.user_id,p.company_id) OR iam_same_person(native.source_user_id,project_source_viewer.user_id,p.company_id))
 AND (native.kind<>'allocation' OR TRUE AND iam_role_allows(project_source_viewer.role,p.company_id,'finance.read') AND (project_source_viewer.branch_id IS NULL OR p.branch_id=project_source_viewer.branch_id) AND (project_source_viewer.department_id IS NULL OR p.department_id=project_source_viewer.department_id)) END) ORDER BY evaluation_project.updated_at DESC LIMIT 100"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS_FINANCE: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS_FINANCE, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS_FINANCE, bind_count: 13 };

pub const RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS: &str = "projects_rd_people_evaluation_project_rows_records";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS: &str = r#"SELECT evaluation_project.id,evaluation_project.title,evaluation_project.version,evaluation_project.updated_at FROM staff_projects evaluation_project JOIN staff_project_members m ON m.project_id=evaluation_project.id WHERE evaluation_project.company_id=? AND m.user_id=? AND (?::text IS NULL OR evaluation_project.id=?) AND (?::text IS NULL OR evaluation_project.branch_id=?) AND (?::text IS NULL OR evaluation_project.department_id=?) AND EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects
 UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones
 UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs
 UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations
 UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs
 UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN project_source_viewer
 WHERE native.kind='project' AND native.id=evaluation_project.id AND native.company_id=evaluation_project.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=project_source_viewer.assignment_id AND g.user_id=project_source_viewer.user_id AND g.role=project_source_viewer.role AND g.company_id=native.company_id
 AND iam_assignment_active(g.id,project_source_viewer.now_ms) AND iam_principal_active(g.user_id,g.company_id,project_source_viewer.now_ms) AND iam_role_allows(g.role,g.company_id,'records.read')
 AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_source_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_source_viewer.department_id)) AND ((native.capability='projects.wbs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.tasks' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.time' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.costs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1))))) OR (native.capability='projects.handover' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))))
 AND CASE WHEN native.kind='task' THEN EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_source_viewer.now_ms AND sd.expires_at>project_source_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=native.id AND project_task_record.company_id=native.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_source_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_source_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_source_viewer.now_ms AND a.valid_until>project_source_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_source_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) ELSE (p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))
 AND (native.kind<>'work_log' OR iam_same_person(p.owner_user_id,project_source_viewer.user_id,p.company_id) OR iam_same_person(native.source_user_id,project_source_viewer.user_id,p.company_id))
 AND (native.kind<>'allocation' OR FALSE AND iam_role_allows(project_source_viewer.role,p.company_id,'finance.read') AND (project_source_viewer.branch_id IS NULL OR p.branch_id=project_source_viewer.branch_id) AND (project_source_viewer.department_id IS NULL OR p.department_id=project_source_viewer.department_id)) END) ORDER BY evaluation_project.updated_at DESC LIMIT 100"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS, bind_count: 13 };

pub const RD_PEOPLE_EVALUATION_PROJECT_ROWS_FINANCE: &str = "projects_rd_people_evaluation_project_rows_finance";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_FINANCE: &str = r#"SELECT evaluation_project.id,evaluation_project.title,evaluation_project.version,evaluation_project.updated_at FROM staff_projects evaluation_project JOIN staff_project_members m ON m.project_id=evaluation_project.id WHERE evaluation_project.company_id=? AND m.user_id=? AND (?::text IS NULL OR evaluation_project.id=?) AND (?::text IS NULL OR evaluation_project.branch_id=?) AND (?::text IS NULL OR evaluation_project.department_id=?) AND EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects
 UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones
 UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs
 UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations
 UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs
 UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN project_source_viewer
 WHERE native.kind='project' AND native.id=evaluation_project.id AND native.company_id=evaluation_project.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=project_source_viewer.assignment_id AND g.user_id=project_source_viewer.user_id AND g.role=project_source_viewer.role AND g.company_id=native.company_id
 AND iam_assignment_active(g.id,project_source_viewer.now_ms) AND iam_principal_active(g.user_id,g.company_id,project_source_viewer.now_ms) AND iam_role_allows(g.role,g.company_id,'records.read')
 AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_source_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_source_viewer.department_id)) AND ((native.capability='projects.wbs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.tasks' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.time' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.costs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1))))) OR (native.capability='projects.handover' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))))
 AND CASE WHEN native.kind='task' THEN EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_source_viewer.now_ms AND sd.expires_at>project_source_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=native.id AND project_task_record.company_id=native.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_source_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_source_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_source_viewer.now_ms AND a.valid_until>project_source_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_source_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) ELSE (p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))
 AND (native.kind<>'work_log' OR iam_same_person(p.owner_user_id,project_source_viewer.user_id,p.company_id) OR iam_same_person(native.source_user_id,project_source_viewer.user_id,p.company_id))
 AND (native.kind<>'allocation' OR TRUE AND iam_role_allows(project_source_viewer.role,p.company_id,'finance.read') AND (project_source_viewer.branch_id IS NULL OR p.branch_id=project_source_viewer.branch_id) AND (project_source_viewer.department_id IS NULL OR p.department_id=project_source_viewer.department_id)) END) ORDER BY evaluation_project.updated_at DESC LIMIT 100"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_FINANCE: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_ROWS_FINANCE, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_FINANCE, bind_count: 13 };

pub const RD_PEOPLE_EVALUATION_PROJECT_ROWS_NONE: &str = "projects_rd_people_evaluation_project_rows_none";
const SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_NONE: &str = r#"SELECT evaluation_project.id,evaluation_project.title,evaluation_project.version,evaluation_project.updated_at FROM staff_projects evaluation_project JOIN staff_project_members m ON m.project_id=evaluation_project.id WHERE evaluation_project.company_id=? AND m.user_id=? AND (?::text IS NULL OR evaluation_project.id=?) AND (?::text IS NULL OR evaluation_project.branch_id=?) AND (?::text IS NULL OR evaluation_project.department_id=?) AND EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects
 UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones
 UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs
 UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations
 UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs
 UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN project_source_viewer
 WHERE native.kind='project' AND native.id=evaluation_project.id AND native.company_id=evaluation_project.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=project_source_viewer.assignment_id AND g.user_id=project_source_viewer.user_id AND g.role=project_source_viewer.role AND g.company_id=native.company_id
 AND iam_assignment_active(g.id,project_source_viewer.now_ms) AND iam_principal_active(g.user_id,g.company_id,project_source_viewer.now_ms) AND iam_role_allows(g.role,g.company_id,'records.read')
 AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_source_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_source_viewer.department_id)) AND ((native.capability='projects.wbs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.tasks' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.time' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))) OR (native.capability='projects.costs' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1))))) OR (native.capability='projects.handover' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=native.company_id AND starts_at<=project_source_viewer.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=native.company_id AND retained_at<=project_source_viewer.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))))
 AND CASE WHEN native.kind='task' THEN EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=project_source_viewer.now_ms AND sd.expires_at>project_source_viewer.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegation ON TRUE
 WHERE project_task_record.id=native.id AND project_task_record.company_id=native.company_id AND (
 iam_same_person(project_task_record.creator_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(project_task_record.assignee_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR iam_same_person(delegation.delegate_user_id,project_source_viewer.user_id,project_task_record.company_id) OR iam_same_person(parent_project.owner_user_id,project_source_viewer.user_id,project_task_record.company_id)
 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=project_source_viewer.user_id)
 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=project_task_record.id AND ai.company_id=project_task_record.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,project_source_viewer.user_id,ai.company_id))))
 AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post ON project_task_post.id=origin.post_id WHERE origin.task_id=project_task_record.id AND (project_task_post.id IS NULL OR project_task_post.state<>'published' OR NOT (EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=project_source_viewer.user_id AND a.company_id=project_task_post.company_id AND a.revoked_at IS NULL AND a.valid_from<=project_source_viewer.now_ms AND a.valid_until>project_source_viewer.now_ms AND (
    (project_task_post.branch_id IS NULL AND project_task_post.department_id IS NULL)
    OR (project_task_post.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=project_task_post.department_id)
    OR (project_task_post.department_id IS NULL AND project_task_post.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=project_task_post.branch_id)
      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=project_task_post.branch_id))
    ))
  ) AND (
    project_task_post.audience_kind IS NULL OR project_task_post.audience_kind IN ('company','branch','department')
    OR (project_task_post.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=project_task_post.id AND sp.user_id=a.user_id))
    OR (project_task_post.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=project_task_post.audience_id AND mt.company_id=project_task_post.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (project_task_post.audience_kind='project' AND EXISTS(
      SELECT 1 FROM staff_projects pr WHERE pr.id=project_task_post.audience_id AND pr.company_id=project_task_post.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))
  ) AND (NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record') OR a.id=project_source_viewer.assignment_id)
  AND (project_task_post.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=project_task_post.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=project_task_post.company_id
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
      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=project_task_post.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))
    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=project_task_post.id AND ps.source_kind='pms_record'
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
      AND pr.company_id=project_task_post.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=a.user_id AND pa.company_id=pr.company_id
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
    ))))))))) ELSE (p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))
 AND (native.kind<>'work_log' OR iam_same_person(p.owner_user_id,project_source_viewer.user_id,p.company_id) OR iam_same_person(native.source_user_id,project_source_viewer.user_id,p.company_id))
 AND (native.kind<>'allocation' OR FALSE AND iam_role_allows(project_source_viewer.role,p.company_id,'finance.read') AND (project_source_viewer.branch_id IS NULL OR p.branch_id=project_source_viewer.branch_id) AND (project_source_viewer.department_id IS NULL OR p.department_id=project_source_viewer.department_id)) END) ORDER BY evaluation_project.updated_at DESC LIMIT 100"#;
const READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_NONE: NativeReadStatement = NativeReadStatement { kind: RD_PEOPLE_EVALUATION_PROJECT_ROWS_NONE, sql: SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_NONE, bind_count: 13 };

/// Native successors of the six audit-flagged Projects executive-main
/// evidence prepares in `executive-main-evidence-sources.ts` (milestone
/// search/by-id, dependency search/by-id, actual-hours and posted-cost
/// by-id). Census (`.scratch/dev/render/projects-exec-main-evidence-census.ts`,
/// all 20 open compositions validated byte-identical against captured calls):
/// each site varies only by purchase-probe mode (open `SELECT * FROM
/// staff_projects` with no source binds, vs enforced `project_metric_owned`
/// source carrying 3 binds, 6 for posted-cost) and, for searches, query/cursor
/// presence: 8+2+8+2+4 = 24 kinds. The scheduled-feature predicate renders
/// `TRUE` outside production (the census environment, as in the earlier
/// Projects registrations); in production it renders `FALSE` for `projects`.
/// Binds keep the retired order exactly: source args first, then cohort/scope
/// values, then query/cursor/id/filter values, then limit+1 for searches.
/// The actual-evidence search prepare is registered in the following block.
pub const RD_EXEC_MILESTONE_SEARCH_OPEN: &str = "projects_rd_exec_milestone_search_open";
const SQL_RD_EXEC_MILESTONE_SEARCH_OPEN: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_MILESTONE_SEARCH_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_SEARCH_OPEN, sql: SQL_RD_EXEC_MILESTONE_SEARCH_OPEN, bind_count: 11 };

pub const RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY: &str = "projects_rd_exec_milestone_search_open_query";
const SQL_RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? AND (position(lower(?) in lower(m.title))>0 OR position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(h.legal_name))>0 OR position(lower(?) in lower(m.state))>0) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY, sql: SQL_RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY, bind_count: 15 };

pub const RD_EXEC_MILESTONE_SEARCH_OPEN_CURSOR: &str = "projects_rd_exec_milestone_search_open_cursor";
const SQL_RD_EXEC_MILESTONE_SEARCH_OPEN_CURSOR: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? AND (m.due_at,m.id)>(?,?) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_MILESTONE_SEARCH_OPEN_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_SEARCH_OPEN_CURSOR, sql: SQL_RD_EXEC_MILESTONE_SEARCH_OPEN_CURSOR, bind_count: 13 };

pub const RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY_CURSOR: &str = "projects_rd_exec_milestone_search_open_query_cursor";
const SQL_RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY_CURSOR: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? AND (position(lower(?) in lower(m.title))>0 OR position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(h.legal_name))>0 OR position(lower(?) in lower(m.state))>0) AND (m.due_at,m.id)>(?,?) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY_CURSOR, sql: SQL_RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY_CURSOR, bind_count: 17 };

pub const RD_EXEC_MILESTONE_SEARCH_ENFORCED: &str = "projects_rd_exec_milestone_search_enforced";
const SQL_RD_EXEC_MILESTONE_SEARCH_ENFORCED: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_MILESTONE_SEARCH_ENFORCED: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_SEARCH_ENFORCED, sql: SQL_RD_EXEC_MILESTONE_SEARCH_ENFORCED, bind_count: 14 };

pub const RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY: &str = "projects_rd_exec_milestone_search_enforced_query";
const SQL_RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? AND (position(lower(?) in lower(m.title))>0 OR position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(h.legal_name))>0 OR position(lower(?) in lower(m.state))>0) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY, sql: SQL_RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY, bind_count: 18 };

pub const RD_EXEC_MILESTONE_SEARCH_ENFORCED_CURSOR: &str = "projects_rd_exec_milestone_search_enforced_cursor";
const SQL_RD_EXEC_MILESTONE_SEARCH_ENFORCED_CURSOR: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? AND (m.due_at,m.id)>(?,?) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_MILESTONE_SEARCH_ENFORCED_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_SEARCH_ENFORCED_CURSOR, sql: SQL_RD_EXEC_MILESTONE_SEARCH_ENFORCED_CURSOR, bind_count: 16 };

pub const RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY_CURSOR: &str = "projects_rd_exec_milestone_search_enforced_query_cursor";
const SQL_RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY_CURSOR: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? AND (position(lower(?) in lower(m.title))>0 OR position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(h.legal_name))>0 OR position(lower(?) in lower(m.state))>0) AND (m.due_at,m.id)>(?,?) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY_CURSOR, sql: SQL_RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY_CURSOR, bind_count: 20 };

pub const RD_EXEC_MILESTONE_READ_OPEN: &str = "projects_rd_exec_milestone_read_open";
const SQL_RD_EXEC_MILESTONE_READ_OPEN: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? AND m.id=? LIMIT 1"#;
const READ_RD_EXEC_MILESTONE_READ_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_READ_OPEN, sql: SQL_RD_EXEC_MILESTONE_READ_OPEN, bind_count: 11 };

pub const RD_EXEC_MILESTONE_READ_ENFORCED: &str = "projects_rd_exec_milestone_read_enforced";
const SQL_RD_EXEC_MILESTONE_READ_ENFORCED: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.owner_user_id,
      COALESCE(h.legal_name,m.owner_user_id) owner_name,m.state,m.version
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? AND m.id=? LIMIT 1"#;
const READ_RD_EXEC_MILESTONE_READ_ENFORCED: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_MILESTONE_READ_ENFORCED, sql: SQL_RD_EXEC_MILESTONE_READ_ENFORCED, bind_count: 14 };

pub const RD_EXEC_DEPENDENCY_SEARCH_OPEN: &str = "projects_rd_exec_dependency_search_open";
const SQL_RD_EXEC_DEPENDENCY_SEARCH_OPEN: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_DEPENDENCY_SEARCH_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_SEARCH_OPEN, sql: SQL_RD_EXEC_DEPENDENCY_SEARCH_OPEN, bind_count: 10 };

pub const RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY: &str = "projects_rd_exec_dependency_search_open_query";
const SQL_RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') AND (position(lower(?) in lower(m.title))>0 OR position(lower(?) in lower(p.title))>0 OR EXISTS(
      SELECT 1 FROM staff_project_milestone_dependencies search_dependency
      JOIN staff_project_milestones prerequisite ON prerequisite.id=search_dependency.predecessor_milestone_id
      WHERE search_dependency.company_id=p.company_id AND search_dependency.project_id=p.id
        AND search_dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed'
        AND position(lower(?) in lower(prerequisite.title))>0)) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY, sql: SQL_RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY, bind_count: 13 };

pub const RD_EXEC_DEPENDENCY_SEARCH_OPEN_CURSOR: &str = "projects_rd_exec_dependency_search_open_cursor";
const SQL_RD_EXEC_DEPENDENCY_SEARCH_OPEN_CURSOR: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') AND (m.due_at,m.id)>(?,?) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_DEPENDENCY_SEARCH_OPEN_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_SEARCH_OPEN_CURSOR, sql: SQL_RD_EXEC_DEPENDENCY_SEARCH_OPEN_CURSOR, bind_count: 12 };

pub const RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY_CURSOR: &str = "projects_rd_exec_dependency_search_open_query_cursor";
const SQL_RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY_CURSOR: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') AND (position(lower(?) in lower(m.title))>0 OR position(lower(?) in lower(p.title))>0 OR EXISTS(
      SELECT 1 FROM staff_project_milestone_dependencies search_dependency
      JOIN staff_project_milestones prerequisite ON prerequisite.id=search_dependency.predecessor_milestone_id
      WHERE search_dependency.company_id=p.company_id AND search_dependency.project_id=p.id
        AND search_dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed'
        AND position(lower(?) in lower(prerequisite.title))>0)) AND (m.due_at,m.id)>(?,?) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY_CURSOR, sql: SQL_RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY_CURSOR, bind_count: 15 };

pub const RD_EXEC_DEPENDENCY_SEARCH_ENFORCED: &str = "projects_rd_exec_dependency_search_enforced";
const SQL_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_SEARCH_ENFORCED, sql: SQL_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED, bind_count: 13 };

pub const RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY: &str = "projects_rd_exec_dependency_search_enforced_query";
const SQL_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') AND (position(lower(?) in lower(m.title))>0 OR position(lower(?) in lower(p.title))>0 OR EXISTS(
      SELECT 1 FROM staff_project_milestone_dependencies search_dependency
      JOIN staff_project_milestones prerequisite ON prerequisite.id=search_dependency.predecessor_milestone_id
      WHERE search_dependency.company_id=p.company_id AND search_dependency.project_id=p.id
        AND search_dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed'
        AND position(lower(?) in lower(prerequisite.title))>0)) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY, sql: SQL_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY, bind_count: 16 };

pub const RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_CURSOR: &str = "projects_rd_exec_dependency_search_enforced_cursor";
const SQL_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_CURSOR: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') AND (m.due_at,m.id)>(?,?) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_CURSOR, sql: SQL_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_CURSOR, bind_count: 15 };

pub const RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY_CURSOR: &str = "projects_rd_exec_dependency_search_enforced_query_cursor";
const SQL_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY_CURSOR: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') AND (position(lower(?) in lower(m.title))>0 OR position(lower(?) in lower(p.title))>0 OR EXISTS(
      SELECT 1 FROM staff_project_milestone_dependencies search_dependency
      JOIN staff_project_milestones prerequisite ON prerequisite.id=search_dependency.predecessor_milestone_id
      WHERE search_dependency.company_id=p.company_id AND search_dependency.project_id=p.id
        AND search_dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed'
        AND position(lower(?) in lower(prerequisite.title))>0)) AND (m.due_at,m.id)>(?,?) ORDER BY m.due_at,m.id LIMIT ?"#;
const READ_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY_CURSOR, sql: SQL_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY_CURSOR, bind_count: 18 };

pub const RD_EXEC_DEPENDENCY_READ_OPEN: &str = "projects_rd_exec_dependency_read_open";
const SQL_RD_EXEC_DEPENDENCY_READ_OPEN: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') AND m.id=? LIMIT 1"#;
const READ_RD_EXEC_DEPENDENCY_READ_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_READ_OPEN, sql: SQL_RD_EXEC_DEPENDENCY_READ_OPEN, bind_count: 10 };

pub const RD_EXEC_DEPENDENCY_READ_ENFORCED: &str = "projects_rd_exec_dependency_read_enforced";
const SQL_RD_EXEC_DEPENDENCY_READ_ENFORCED: &str = r#"SELECT m.id,m.project_id,p.title project_title,m.title,m.due_at,m.state,m.version,
      COALESCE(blockers.items,'[]'::jsonb)::text blockers_json
    FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
    LEFT JOIN LATERAL (
      SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items
      FROM staff_project_milestone_dependencies dependency
      JOIN staff_project_milestones pr ON pr.id=dependency.predecessor_milestone_id AND pr.company_id=dependency.company_id AND pr.project_id=dependency.project_id
      WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id AND dependency.successor_milestone_id=m.id AND pr.state<>'completed'
    ) blockers ON true
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') AND m.id=? LIMIT 1"#;
const READ_RD_EXEC_DEPENDENCY_READ_ENFORCED: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_DEPENDENCY_READ_ENFORCED, sql: SQL_RD_EXEC_DEPENDENCY_READ_ENFORCED, bind_count: 13 };

pub const RD_EXEC_ACTUAL_HOURS_READ_OPEN: &str = "projects_rd_exec_actual_hours_read_open";
const SQL_RD_EXEC_ACTUAL_HOURS_READ_OPEN: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (SELECT * FROM staff_projects) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.id=? AND l.state='approved' AND l.work_date BETWEEN ? AND ?
        AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) LIMIT 1"#;
const READ_RD_EXEC_ACTUAL_HOURS_READ_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_READ_OPEN, sql: SQL_RD_EXEC_ACTUAL_HOURS_READ_OPEN, bind_count: 12 };

pub const RD_EXEC_ACTUAL_HOURS_READ_ENFORCED: &str = "projects_rd_exec_actual_hours_read_enforced";
const SQL_RD_EXEC_ACTUAL_HOURS_READ_ENFORCED: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.id=? AND l.state='approved' AND l.work_date BETWEEN ? AND ?
        AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) LIMIT 1"#;
const READ_RD_EXEC_ACTUAL_HOURS_READ_ENFORCED: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_READ_ENFORCED, sql: SQL_RD_EXEC_ACTUAL_HOURS_READ_ENFORCED, bind_count: 15 };

pub const RD_EXEC_POSTED_COST_READ_OPEN: &str = "projects_rd_exec_posted_cost_read_open";
const SQL_RD_EXEC_POSTED_COST_READ_OPEN: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,l.id journal_line_id,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (SELECT * FROM staff_projects) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.id=? AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ? LIMIT 1"#;
const READ_RD_EXEC_POSTED_COST_READ_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_READ_OPEN, sql: SQL_RD_EXEC_POSTED_COST_READ_OPEN, bind_count: 11 };

pub const RD_EXEC_POSTED_COST_READ_ENFORCED: &str = "projects_rd_exec_posted_cost_read_enforced";
const SQL_RD_EXEC_POSTED_COST_READ_ENFORCED: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,l.id journal_line_id,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND TRUE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.id=? AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ? LIMIT 1"#;
const READ_RD_EXEC_POSTED_COST_READ_ENFORCED: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_READ_ENFORCED, sql: SQL_RD_EXEC_POSTED_COST_READ_ENFORCED, bind_count: 17 };


/// Native successors of the remaining Projects actual-evidence search
/// prepare in `executive-main-evidence-sources.ts`
/// (`factsSearchProjectActualEvidence`, both metrics). Census
/// (`.scratch/dev/render/projects-exec-main-evidence-census.ts`): each
/// metric varies only by purchase-probe mode (open `SELECT * FROM
/// staff_projects` with no source binds, vs enforced
/// `project_metric_owned` source carrying 3 binds for actual-hours and
/// 6 for posted-cost) and query/cursor presence: 8+8 = 16 kinds. The
/// scheduled-feature predicate renders `TRUE` outside production (the
/// census environment, as in the earlier Projects registrations); in
/// production it renders `FALSE` for `projects`. Binds keep the retired
/// order exactly: source args first, then scope values, per-metric
/// filter values, query values, cursor values, then limit+1.
pub const RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN: &str = "projects_rd_exec_actual_hours_search_open";
const SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (SELECT * FROM staff_projects) p ON p.id=l.project_id AND p.company_id=l.company_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.state='approved' AND l.work_date BETWEEN ? AND ? AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) ORDER BY l.work_date::text,l.id LIMIT ?"#;
const READ_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN, sql: SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN, bind_count: 12 };

pub const RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY: &str = "projects_rd_exec_actual_hours_search_open_query";
const SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (SELECT * FROM staff_projects) p ON p.id=l.project_id AND p.company_id=l.company_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.state='approved' AND l.work_date BETWEEN ? AND ? AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) AND (position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(l.work_date::text))>0 OR position(lower(?) in lower(l.user_id))>0) ORDER BY l.work_date::text,l.id LIMIT ?"#;
const READ_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY, sql: SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY, bind_count: 15 };

pub const RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_CURSOR: &str = "projects_rd_exec_actual_hours_search_open_cursor";
const SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_CURSOR: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (SELECT * FROM staff_projects) p ON p.id=l.project_id AND p.company_id=l.company_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.state='approved' AND l.work_date BETWEEN ? AND ? AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) AND (l.work_date::text,l.id)>(?,?) ORDER BY l.work_date::text,l.id LIMIT ?"#;
const READ_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_CURSOR, sql: SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_CURSOR, bind_count: 14 };

pub const RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY_CURSOR: &str = "projects_rd_exec_actual_hours_search_open_query_cursor";
const SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY_CURSOR: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (SELECT * FROM staff_projects) p ON p.id=l.project_id AND p.company_id=l.company_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.state='approved' AND l.work_date BETWEEN ? AND ? AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) AND (position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(l.work_date::text))>0 OR position(lower(?) in lower(l.user_id))>0) AND (l.work_date::text,l.id)>(?,?) ORDER BY l.work_date::text,l.id LIMIT ?"#;
const READ_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY_CURSOR, sql: SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY_CURSOR, bind_count: 17 };

pub const RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED: &str = "projects_rd_exec_actual_hours_search_enforced";
const SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=l.project_id AND p.company_id=l.company_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.state='approved' AND l.work_date BETWEEN ? AND ? AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) ORDER BY l.work_date::text,l.id LIMIT ?"#;
const READ_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED, sql: SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED, bind_count: 15 };

pub const RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY: &str = "projects_rd_exec_actual_hours_search_enforced_query";
const SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=l.project_id AND p.company_id=l.company_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.state='approved' AND l.work_date BETWEEN ? AND ? AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) AND (position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(l.work_date::text))>0 OR position(lower(?) in lower(l.user_id))>0) ORDER BY l.work_date::text,l.id LIMIT ?"#;
const READ_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY, sql: SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY, bind_count: 18 };

pub const RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_CURSOR: &str = "projects_rd_exec_actual_hours_search_enforced_cursor";
const SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_CURSOR: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=l.project_id AND p.company_id=l.company_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.state='approved' AND l.work_date BETWEEN ? AND ? AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) AND (l.work_date::text,l.id)>(?,?) ORDER BY l.work_date::text,l.id LIMIT ?"#;
const READ_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_CURSOR, sql: SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_CURSOR, bind_count: 17 };

pub const RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY_CURSOR: &str = "projects_rd_exec_actual_hours_search_enforced_query_cursor";
const SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY_CURSOR: &str = r#"SELECT l.id,l.project_id,p.title project_title,l.work_date::text work_date,l.work_date::text sort_date,
        l.minutes,l.user_id,l.state,l.version
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=l.project_id AND p.company_id=l.company_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND l.state='approved' AND l.work_date BETWEEN ? AND ? AND (iam_same_person(p.owner_user_id,?,p.company_id) OR iam_same_person(l.user_id,?,p.company_id)) AND (position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(l.work_date::text))>0 OR position(lower(?) in lower(l.user_id))>0) AND (l.work_date::text,l.id)>(?,?) ORDER BY l.work_date::text,l.id LIMIT ?"#;
const READ_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY_CURSOR, sql: SQL_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY_CURSOR, bind_count: 20 };

pub const RD_EXEC_POSTED_COST_SEARCH_OPEN: &str = "projects_rd_exec_posted_cost_search_open";
const SQL_RD_EXEC_POSTED_COST_SEARCH_OPEN: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (SELECT * FROM staff_projects) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense') AND j.currency=? AND j.entry_date BETWEEN ? AND ? ORDER BY j.entry_date::text,a.id LIMIT ?"#;
const READ_RD_EXEC_POSTED_COST_SEARCH_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_SEARCH_OPEN, sql: SQL_RD_EXEC_POSTED_COST_SEARCH_OPEN, bind_count: 11 };

pub const RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY: &str = "projects_rd_exec_posted_cost_search_open_query";
const SQL_RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (SELECT * FROM staff_projects) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense') AND j.currency=? AND j.entry_date BETWEEN ? AND ? AND (position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(j.journal_number))>0 OR position(lower(?) in lower(ac.code||' '||ac.name))>0) ORDER BY j.entry_date::text,a.id LIMIT ?"#;
const READ_RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY, sql: SQL_RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY, bind_count: 14 };

pub const RD_EXEC_POSTED_COST_SEARCH_OPEN_CURSOR: &str = "projects_rd_exec_posted_cost_search_open_cursor";
const SQL_RD_EXEC_POSTED_COST_SEARCH_OPEN_CURSOR: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (SELECT * FROM staff_projects) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense') AND j.currency=? AND j.entry_date BETWEEN ? AND ? AND (j.entry_date::text,a.id)>(?,?) ORDER BY j.entry_date::text,a.id LIMIT ?"#;
const READ_RD_EXEC_POSTED_COST_SEARCH_OPEN_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_SEARCH_OPEN_CURSOR, sql: SQL_RD_EXEC_POSTED_COST_SEARCH_OPEN_CURSOR, bind_count: 13 };

pub const RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY_CURSOR: &str = "projects_rd_exec_posted_cost_search_open_query_cursor";
const SQL_RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY_CURSOR: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (SELECT * FROM staff_projects) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense') AND j.currency=? AND j.entry_date BETWEEN ? AND ? AND (position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(j.journal_number))>0 OR position(lower(?) in lower(ac.code||' '||ac.name))>0) AND (j.entry_date::text,a.id)>(?,?) ORDER BY j.entry_date::text,a.id LIMIT ?"#;
const READ_RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY_CURSOR, sql: SQL_RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY_CURSOR, bind_count: 16 };

pub const RD_EXEC_POSTED_COST_SEARCH_ENFORCED: &str = "projects_rd_exec_posted_cost_search_enforced";
const SQL_RD_EXEC_POSTED_COST_SEARCH_ENFORCED: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND TRUE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense') AND j.currency=? AND j.entry_date BETWEEN ? AND ? ORDER BY j.entry_date::text,a.id LIMIT ?"#;
const READ_RD_EXEC_POSTED_COST_SEARCH_ENFORCED: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_SEARCH_ENFORCED, sql: SQL_RD_EXEC_POSTED_COST_SEARCH_ENFORCED, bind_count: 17 };

pub const RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY: &str = "projects_rd_exec_posted_cost_search_enforced_query";
const SQL_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND TRUE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense') AND j.currency=? AND j.entry_date BETWEEN ? AND ? AND (position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(j.journal_number))>0 OR position(lower(?) in lower(ac.code||' '||ac.name))>0) ORDER BY j.entry_date::text,a.id LIMIT ?"#;
const READ_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY, sql: SQL_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY, bind_count: 20 };

pub const RD_EXEC_POSTED_COST_SEARCH_ENFORCED_CURSOR: &str = "projects_rd_exec_posted_cost_search_enforced_cursor";
const SQL_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_CURSOR: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND TRUE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense') AND j.currency=? AND j.entry_date BETWEEN ? AND ? AND (j.entry_date::text,a.id)>(?,?) ORDER BY j.entry_date::text,a.id LIMIT ?"#;
const READ_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_SEARCH_ENFORCED_CURSOR, sql: SQL_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_CURSOR, bind_count: 19 };

pub const RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY_CURSOR: &str = "projects_rd_exec_posted_cost_search_enforced_query_cursor";
const SQL_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY_CURSOR: &str = r#"SELECT a.id,a.project_id,p.title project_title,j.entry_date::text entry_date,j.entry_date::text sort_date,
        j.id journal_id,j.journal_number,j.currency,ac.code account_code,ac.name account_name,
        a.amount_minor::text amount_minor,a.state,a.version
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND TRUE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
    AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id))) AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense') AND j.currency=? AND j.entry_date BETWEEN ? AND ? AND (position(lower(?) in lower(p.title))>0 OR position(lower(?) in lower(j.journal_number))>0 OR position(lower(?) in lower(ac.code||' '||ac.name))>0) AND (j.entry_date::text,a.id)>(?,?) ORDER BY j.entry_date::text,a.id LIMIT ?"#;
const READ_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY_CURSOR: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY_CURSOR, sql: SQL_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY_CURSOR, bind_count: 22 };


/// Native successors of the two audit-flagged Projects collaboration-home
/// audience reads in `collaboration-home-sources.ts`
/// (`socialProjectAudienceOptions` and `socialProjectAudienceSource`).
/// Census (`.scratch/dev/render/projects-collab-home-census-r2.ts`, helpers
/// imported from the source file): site 1 varies by purchase-probe mode
/// (open `TRUE` arm with no role bind/scheduled/permitted arm, vs enforced
/// carrying the `records.read` TRUE/FALSE arm, the fixed projects.wbs
/// history purchase probe and one role bind), by `actor.authority` presence
/// (active-work-context arm, +6 binds) and by `iam.hrAppointmentVersion`
/// presence (HR-seat arm, +4 binds): 4 open + 8 enforced = 12 kinds. Site 2
/// runs only in enforced mode, so it registers the same 8 enforced variants
/// with the trailing project-id bind: 12 + 8 = 20 kinds total. The
/// scheduled-feature predicate for `projects` renders `TRUE` outside
/// production (the census environment, as in the earlier Projects
/// registrations); the production `FALSE` render is registered below as
/// the 16 `_PROD` kinds (8 options + 8 source), and the dynamic
/// engineering-verification render is served by the validated ENG
/// templates in `native_read_plan.rs`. No TypeScript fallback remains
/// for either site: the caller dispatches every render to a native kind.
/// Binds keep the retired order exactly: company/branch/department, the
/// current-assignment scope args, owner/member user ids, then the role bind
/// (enforced only), then the project id (site 2 only).
pub const RD_SOCIAL_AUDIENCE_OPTIONS_OPEN: &str = "projects_rd_social_audience_options_open";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_OPEN, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN, bind_count: 21 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_HR: &str = "projects_rd_social_audience_options_open_hr";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_HR, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_HR, bind_count: 25 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH: &str = "projects_rd_social_audience_options_open_auth";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH, bind_count: 27 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH_HR: &str = "projects_rd_social_audience_options_open_auth_hr";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH_HR, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH_HR, bind_count: 31 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF: &str = "projects_rd_social_audience_options_enf";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF, bind_count: 22 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR: &str = "projects_rd_social_audience_options_enf_hr";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR, bind_count: 26 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH: &str = "projects_rd_social_audience_options_enf_auth";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH, bind_count: 28 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR: &str = "projects_rd_social_audience_options_enf_auth_hr";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR, bind_count: 32 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM: &str = "projects_rd_social_audience_options_enf_noperm";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM, bind_count: 22 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR: &str = "projects_rd_social_audience_options_enf_noperm_hr";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR, bind_count: 26 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH: &str = "projects_rd_social_audience_options_enf_noperm_auth";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH, bind_count: 28 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR: &str = "projects_rd_social_audience_options_enf_noperm_auth_hr";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR, bind_count: 32 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF: &str = "projects_rd_social_audience_source_enf";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF, bind_count: 23 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR: &str = "projects_rd_social_audience_source_enf_hr";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR, bind_count: 27 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH: &str = "projects_rd_social_audience_source_enf_auth";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH, bind_count: 29 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR: &str = "projects_rd_social_audience_source_enf_auth_hr";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR, bind_count: 33 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM: &str = "projects_rd_social_audience_source_enf_noperm";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM, bind_count: 23 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR: &str = "projects_rd_social_audience_source_enf_noperm_hr";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR, bind_count: 27 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH: &str = "projects_rd_social_audience_source_enf_noperm_auth";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH, bind_count: 29 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR: &str = "projects_rd_social_audience_source_enf_noperm_auth_hr";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR, bind_count: 33 };
/// Native successors of the audit-flagged Projects executive metric grouped
/// read in `executive-metric-projections.ts` (the single sql-value prepare).
/// Census (`.scratch/dev/render/projects-exec-metric-census-r2.ts`, real
/// helpers; 5 metric ids x 19 breakdowns x open/enforced, actor-invariant):
/// projects ignores breakdown (1 shape), overdue collapses to default /
/// project / owner / other (15 remaining breakdowns share the constant-label
/// GROUP BY 1 shape), dependency-blockers to default / project, actual-hours
/// to default / month / project. The overdue age-band shape embeds the
/// per-call reference timestamp as a literal in the retired TS, so it is
/// not fixed text there; its parameterized native kinds are registered
/// below. Likewise every enforced render dispatches natively: the fixed
/// `TRUE` kinds here, the production `FALSE` `_PROD` kinds below, and the
/// dynamic engineering shape via the validated ENG templates in
/// `native_read_plan.rs` (scheduled predicate as trailing wire value).
/// No TypeScript fallback remains behind the caller's exact dispatch.
/// This slice registers 20 kinds split per metric (projects 2, overdue 8,
/// dependency-blockers 4, actual-hours 6); project-posted-cost (6 kinds)
/// follows below in this registry. Binds keep the
/// retired order exactly: purchase-source args first (none open, 3 enforced),
/// then cohort/scope values. The native planned statement also feeds the
/// readMetricSources source closure, preserving its contract.
pub const RD_EXEC_METRIC_PROJECTS_OPEN: &str = "projects_rd_exec_metric_projects_open";
const SQL_RD_EXEC_METRIC_PROJECTS_OPEN: &str = r#"SELECT to_char(to_timestamp(p.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM (SELECT * FROM staff_projects) p WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)) AND p.created_at>=? AND p.created_at<? GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_PROJECTS_OPEN: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_PROJECTS_OPEN, sql: SQL_RD_EXEC_METRIC_PROJECTS_OPEN, bind_count: 9 };

pub const RD_EXEC_METRIC_PROJECTS_ENFORCED: &str = "projects_rd_exec_metric_projects_enforced";
const SQL_RD_EXEC_METRIC_PROJECTS_ENFORCED: &str = r#"SELECT to_char(to_timestamp(p.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)) AND p.created_at>=? AND p.created_at<? GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_PROJECTS_ENFORCED: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_PROJECTS_ENFORCED, sql: SQL_RD_EXEC_METRIC_PROJECTS_ENFORCED, bind_count: 12 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_DEFAULT: &str = "projects_rd_exec_metric_overdue_milestones_open_default";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_DEFAULT: &str = r#"SELECT min('Overdue project milestones') label,count(*)::text value FROM staff_project_milestones m
      JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<?  ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_DEFAULT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_DEFAULT, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_DEFAULT, bind_count: 10 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_PROJECT: &str = "projects_rd_exec_metric_overdue_milestones_open_project";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_PROJECT: &str = r#"SELECT min(p.title) label,count(*)::text value FROM staff_project_milestones m
      JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_PROJECT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_PROJECT, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_PROJECT, bind_count: 10 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OWNER: &str = "projects_rd_exec_metric_overdue_milestones_open_owner";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OWNER: &str = r#"SELECT min(COALESCE(h.legal_name,m.owner_user_id)) label,count(*)::text value FROM staff_project_milestones m
      JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY m.owner_user_id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OWNER: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OWNER, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OWNER, bind_count: 10 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OTHER: &str = "projects_rd_exec_metric_overdue_milestones_open_other";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OTHER: &str = r#"SELECT min('Overdue project milestones') label,count(*)::text value FROM staff_project_milestones m
      JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY 1 ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OTHER: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OTHER, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OTHER, bind_count: 10 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT: &str = "projects_rd_exec_metric_overdue_milestones_enforced_default";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT: &str = r#"SELECT min('Overdue project milestones') label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<?  ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT, bind_count: 13 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT: &str = "projects_rd_exec_metric_overdue_milestones_enforced_project";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT: &str = r#"SELECT min(p.title) label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT, bind_count: 13 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER: &str = "projects_rd_exec_metric_overdue_milestones_enforced_owner";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER: &str = r#"SELECT min(COALESCE(h.legal_name,m.owner_user_id)) label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY m.owner_user_id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER, bind_count: 13 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER: &str = "projects_rd_exec_metric_overdue_milestones_enforced_other";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER: &str = r#"SELECT min('Overdue project milestones') label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY 1 ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER, bind_count: 13 };

pub const RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_DEFAULT: &str = "projects_rd_exec_metric_dependency_blockers_open_default";
const SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_DEFAULT: &str = r#"SELECT min('Blocked project dependencies') label,count(*)::text value,count(*)::text count_value
      FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed')  ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_DEFAULT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_DEFAULT, sql: SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_DEFAULT, bind_count: 9 };

pub const RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_PROJECT: &str = "projects_rd_exec_metric_dependency_blockers_open_project";
const SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_PROJECT: &str = r#"SELECT min(p.title) label,count(*)::text value,count(*)::text count_value
      FROM staff_project_milestones m JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_PROJECT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_PROJECT, sql: SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_PROJECT, bind_count: 9 };

pub const RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT: &str = "projects_rd_exec_metric_dependency_blockers_enforced_default";
const SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT: &str = r#"SELECT min('Blocked project dependencies') label,count(*)::text value,count(*)::text count_value
      FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed')  ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT, sql: SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT, bind_count: 12 };

pub const RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT: &str = "projects_rd_exec_metric_dependency_blockers_enforced_project";
const SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT: &str = r#"SELECT min(p.title) label,count(*)::text value,count(*)::text count_value
      FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT, sql: SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT, bind_count: 12 };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_DEFAULT: &str = "projects_rd_exec_metric_actual_hours_open_default";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_DEFAULT: &str = r#"SELECT min('Tracked project hours') label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (SELECT * FROM staff_projects) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
       ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_DEFAULT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_DEFAULT, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_DEFAULT, bind_count: 9 };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_MONTH: &str = "projects_rd_exec_metric_actual_hours_open_month";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_MONTH: &str = r#"SELECT min(substring(l.work_date::text,1,7)) label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (SELECT * FROM staff_projects) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
      GROUP BY substring(l.work_date::text,1,7) ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_MONTH: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_MONTH, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_MONTH, bind_count: 9 };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_PROJECT: &str = "projects_rd_exec_metric_actual_hours_open_project";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_PROJECT: &str = r#"SELECT min(p.title) label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (SELECT * FROM staff_projects) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
      GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_PROJECT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_PROJECT, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_PROJECT, bind_count: 9 };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT: &str = "projects_rd_exec_metric_actual_hours_enforced_default";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT: &str = r#"SELECT min('Tracked project hours') label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
       ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT, bind_count: 12 };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH: &str = "projects_rd_exec_metric_actual_hours_enforced_month";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH: &str = r#"SELECT min(substring(l.work_date::text,1,7)) label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
      GROUP BY substring(l.work_date::text,1,7) ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH, bind_count: 12 };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT: &str = "projects_rd_exec_metric_actual_hours_enforced_project";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT: &str = r#"SELECT min(p.title) label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
      GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT, bind_count: 12 };
/// Follow-up of the posted-cost arm of the executive metric grouped
/// read above (the earlier slice registered the other four metrics): census
/// (`.scratch/dev/render/projects-exec-metric-census-r2.ts`) collapses
/// breakdown to default (all remaining values) / month / project, at 10 binds
/// open and 16 enforced (the enforced purchase source carries the extra
/// finance assignment arm, 6 args). The same gated dispatch applies in the
/// caller: open kinds are fixed here, enforced `TRUE` kinds freeze the
/// non-production scheduled render, production `FALSE` selects the `_PROD`
/// kinds below, and the engineering shape selects the ENG templates in
/// `native_read_plan.rs`; no TypeScript fallback remains. Binds keep
/// the retired order exactly: purchase-source args first, then scope,
/// currency and range values.
pub const RD_EXEC_METRIC_POSTED_COST_OPEN_DEFAULT: &str = "projects_rd_exec_metric_posted_cost_open_default";
const SQL_RD_EXEC_METRIC_POSTED_COST_OPEN_DEFAULT: &str = r#"SELECT min('Posted project cost') label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (SELECT * FROM staff_projects) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
       ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_POSTED_COST_OPEN_DEFAULT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_POSTED_COST_OPEN_DEFAULT, sql: SQL_RD_EXEC_METRIC_POSTED_COST_OPEN_DEFAULT, bind_count: 10 };

pub const RD_EXEC_METRIC_POSTED_COST_OPEN_MONTH: &str = "projects_rd_exec_metric_posted_cost_open_month";
const SQL_RD_EXEC_METRIC_POSTED_COST_OPEN_MONTH: &str = r#"SELECT min(substring(j.entry_date::text,1,7)) label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (SELECT * FROM staff_projects) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
      GROUP BY substring(j.entry_date::text,1,7) ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_POSTED_COST_OPEN_MONTH: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_POSTED_COST_OPEN_MONTH, sql: SQL_RD_EXEC_METRIC_POSTED_COST_OPEN_MONTH, bind_count: 10 };

pub const RD_EXEC_METRIC_POSTED_COST_OPEN_PROJECT: &str = "projects_rd_exec_metric_posted_cost_open_project";
const SQL_RD_EXEC_METRIC_POSTED_COST_OPEN_PROJECT: &str = r#"SELECT min(p.title) label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (SELECT * FROM staff_projects) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
      GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_POSTED_COST_OPEN_PROJECT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_POSTED_COST_OPEN_PROJECT, sql: SQL_RD_EXEC_METRIC_POSTED_COST_OPEN_PROJECT, bind_count: 10 };

pub const RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT: &str = "projects_rd_exec_metric_posted_cost_enforced_default";
const SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT: &str = r#"SELECT min('Posted project cost') label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND TRUE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
       ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT, sql: SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT, bind_count: 16 };

pub const RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH: &str = "projects_rd_exec_metric_posted_cost_enforced_month";
const SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH: &str = r#"SELECT min(substring(j.entry_date::text,1,7)) label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND TRUE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
      GROUP BY substring(j.entry_date::text,1,7) ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH, sql: SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH, bind_count: 16 };

pub const RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT: &str = "projects_rd_exec_metric_posted_cost_enforced_project";
const SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT: &str = r#"SELECT min(p.title) label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND TRUE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
      GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT, sql: SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT, bind_count: 16 };
/// Parameterized successors of the overdue age-band shapes deferred by the
/// earlier metric slices: the retired literal embedded the single captured
/// reference timestamp four times (twice in the label CASE, twice in the
/// GROUP BY CASE); here each occurrence is a positional bind and the
/// thresholds stay literal. Binds interleave in textual order: label now
/// slots, purchase-source args (none open, 3 enforced), cohort values (10,
/// carrying the same captured now), then group now slots — 14 open / 17
/// enforced. Census + boundary equivalence (0 mismatches):
/// `.scratch/dev/render/projects-exec-metric-ageband-census-r2.ts`. Enforced
/// kinds freeze the non-production scheduled render behind the caller's
/// exact gate; production `FALSE` selects the `_PROD` age-band kind below
/// and the engineering shape its ENG template in `native_read_plan.rs`;
/// no literal fallback remains.
pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_AGE_BAND: &str = "projects_rd_exec_metric_overdue_milestones_open_age_band";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_AGE_BAND: &str = r#"SELECT min(CASE WHEN ?-m.due_at<604800000 THEN '0-7 days' WHEN ?-m.due_at<2592000000 THEN '8-30 days' ELSE 'Over 30 days' END) label,count(*)::text value FROM staff_project_milestones m
      JOIN (SELECT * FROM staff_projects) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY CASE WHEN ?-m.due_at<604800000 THEN '0-7 days' WHEN ?-m.due_at<2592000000 THEN '8-30 days' ELSE 'Over 30 days' END ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_AGE_BAND: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_AGE_BAND, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_AGE_BAND, bind_count: 14 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND: &str = "projects_rd_exec_metric_overdue_milestones_enforced_age_band";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND: &str = r#"SELECT min(CASE WHEN ?-m.due_at<604800000 THEN '0-7 days' WHEN ?-m.due_at<2592000000 THEN '8-30 days' ELSE 'Over 30 days' END) label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND TRUE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY CASE WHEN ?-m.due_at<604800000 THEN '0-7 days' WHEN ?-m.due_at<2592000000 THEN '8-30 days' ELSE 'Over 30 days' END ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND, bind_count: 17 };
/// Production (`NODE_ENV=production`, no engineering-verification context)
/// successors of the enforced executive-metric and Social-audience options
/// reads above. Census `.scratch/dev/render/projprod-census-r2.ts` (dev/prod
/// passes; dev renders byte-match the existing `TRUE`-scheduled kinds
/// 190/190): for module `projects` (not a release module) the scheduled
/// predicate renders the fixed literal `FALSE` in production without an
/// engineering context, so each statement below is the corresponding
/// enforced kind with only the scheduled slot changed `TRUE`->`FALSE`
/// (exec: the purchase-source tail `AND TRUE) p`; collab: `AND TRUE AND
/// iam_role_allows`). Binds are unchanged (age-band keeps its parameterized
/// `?` slots). The engineering-attestation render embeds deployment
/// literals (run/source fingerprint/software version/manifest sha) and is
/// not a fixed kind; it is served by the validated ENG templates in
/// `native_read_plan.rs` (the `_PROD` statement with the scheduled slot
/// replaced by the strictly validated trailing wire value), with no
/// TypeScript fallback behind the caller's exact dispatch — the same
/// ENG=PROD-modulo-`FALSE` parity pinned for all 30 templates in
/// `native-lane-27.test.ts`. Site 2 of `collaboration-home-sources.ts`
/// (8 enforced variants) follows below with its own `_PROD` block:
/// 14 + 8 here, plus those 8, = 30 `_PROD` kinds mirroring the 30 ENG
/// templates; its fixed `FALSE` forms are censused in the same pass.
pub const RD_EXEC_METRIC_PROJECTS_ENFORCED_PROD: &str = "projects_rd_exec_metric_projects_enforced_prod";
const SQL_RD_EXEC_METRIC_PROJECTS_ENFORCED_PROD: &str = r#"SELECT to_char(to_timestamp(p.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)) AND p.created_at>=? AND p.created_at<? GROUP BY 1 ORDER BY 1"#;
const READ_RD_EXEC_METRIC_PROJECTS_ENFORCED_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_PROJECTS_ENFORCED_PROD, sql: SQL_RD_EXEC_METRIC_PROJECTS_ENFORCED_PROD, bind_count: 12 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_PROD: &str = "projects_rd_exec_metric_overdue_milestones_enforced_default_prod";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_PROD: &str = r#"SELECT min('Overdue project milestones') label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<?  ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_PROD, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_PROD, bind_count: 13 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_PROD: &str = "projects_rd_exec_metric_overdue_milestones_enforced_project_prod";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_PROD: &str = r#"SELECT min(p.title) label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_PROD, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_PROD, bind_count: 13 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_PROD: &str = "projects_rd_exec_metric_overdue_milestones_enforced_owner_prod";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_PROD: &str = r#"SELECT min(COALESCE(h.legal_name,m.owner_user_id)) label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY m.owner_user_id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_PROD, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_PROD, bind_count: 13 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_PROD: &str = "projects_rd_exec_metric_overdue_milestones_enforced_age_band_prod";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_PROD: &str = r#"SELECT min(CASE WHEN ?-m.due_at<604800000 THEN '0-7 days' WHEN ?-m.due_at<2592000000 THEN '8-30 days' ELSE 'Over 30 days' END) label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY CASE WHEN ?-m.due_at<604800000 THEN '0-7 days' WHEN ?-m.due_at<2592000000 THEN '8-30 days' ELSE 'Over 30 days' END ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_PROD, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_PROD, bind_count: 17 };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_PROD: &str = "projects_rd_exec_metric_overdue_milestones_enforced_other_prod";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_PROD: &str = r#"SELECT min('Overdue project milestones') label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY 1 ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_PROD, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_PROD, bind_count: 13 };

pub const RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_PROD: &str = "projects_rd_exec_metric_dependency_blockers_enforced_default_prod";
const SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_PROD: &str = r#"SELECT min('Blocked project dependencies') label,count(*)::text value,count(*)::text count_value
      FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=m.project_id AND p.company_id=m.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed')  ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_PROD, sql: SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_PROD, bind_count: 12 };

pub const RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_PROD: &str = "projects_rd_exec_metric_dependency_blockers_enforced_project_prod";
const SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_PROD: &str = r#"SELECT min(p.title) label,count(*)::text value,count(*)::text count_value
      FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=m.project_id AND p.company_id=m.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_PROD, sql: SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_PROD, bind_count: 12 };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_PROD: &str = "projects_rd_exec_metric_actual_hours_enforced_default_prod";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_PROD: &str = r#"SELECT min('Tracked project hours') label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
       ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_PROD, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_PROD, bind_count: 12 };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_PROD: &str = "projects_rd_exec_metric_actual_hours_enforced_month_prod";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_PROD: &str = r#"SELECT min(substring(l.work_date::text,1,7)) label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
      GROUP BY substring(l.work_date::text,1,7) ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_PROD, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_PROD, bind_count: 12 };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_PROD: &str = "projects_rd_exec_metric_actual_hours_enforced_project_prod";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_PROD: &str = r#"SELECT min(p.title) label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND FALSE) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
      GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_PROD, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_PROD, bind_count: 12 };

pub const RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_PROD: &str = "projects_rd_exec_metric_posted_cost_enforced_default_prod";
const SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_PROD: &str = r#"SELECT min('Posted project cost') label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND FALSE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
       ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_PROD, sql: SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_PROD, bind_count: 16 };

pub const RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_PROD: &str = "projects_rd_exec_metric_posted_cost_enforced_month_prod";
const SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_PROD: &str = r#"SELECT min(substring(j.entry_date::text,1,7)) label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND FALSE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
      GROUP BY substring(j.entry_date::text,1,7) ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_PROD, sql: SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_PROD, bind_count: 16 };

pub const RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_PROD: &str = "projects_rd_exec_metric_posted_cost_enforced_project_prod";
const SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_PROD: &str = r#"SELECT min(p.title) label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND FALSE) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
      GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_PROD: NativeReadStatement = NativeReadStatement { kind: RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_PROD, sql: SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_PROD, bind_count: 16 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_PROD: &str = "projects_rd_social_audience_options_enf_prod";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_PROD, bind_count: 22 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_PROD: &str = "projects_rd_social_audience_options_enf_hr_prod";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_PROD, bind_count: 26 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_PROD: &str = "projects_rd_social_audience_options_enf_auth_prod";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_PROD, bind_count: 28 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_PROD: &str = "projects_rd_social_audience_options_enf_auth_hr_prod";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_PROD, bind_count: 32 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_PROD: &str = "projects_rd_social_audience_options_enf_noperm_prod";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_PROD, bind_count: 22 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_PROD: &str = "projects_rd_social_audience_options_enf_noperm_hr_prod";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_PROD, bind_count: 26 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_PROD: &str = "projects_rd_social_audience_options_enf_noperm_auth_prod";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_PROD, bind_count: 28 };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_PROD: &str = "projects_rd_social_audience_options_enf_noperm_auth_hr_prod";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_PROD, bind_count: 32 };
/// Production (`NODE_ENV=production`, no engineering-verification context)
/// successors of the enforced Social-audience source reads above: each is
/// the corresponding enforced kind with only the scheduled slot changed
/// `TRUE`->`FALSE` (`AND FALSE AND iam_role_allows`), binds unchanged
/// (trailing project-id bind last). Census
/// `.scratch/dev/render/projprod2-census-r2.ts` prod pass byte-identical to
/// the earlier `projprod-r2` census on the merged tree (0 diffs). The
/// engineering-attestation render embeds deployment literals and is
/// served by the validated ENG templates in `native_read_plan.rs`
/// (the same statement with the scheduled slot replaced by the strictly
/// validated trailing wire value); no TypeScript fallback remains.
pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_PROD: &str = "projects_rd_social_audience_source_enf_prod";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_PROD, bind_count: 23 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_PROD: &str = "projects_rd_social_audience_source_enf_hr_prod";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_PROD, bind_count: 27 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_PROD: &str = "projects_rd_social_audience_source_enf_auth_prod";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_PROD, bind_count: 29 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_PROD: &str = "projects_rd_social_audience_source_enf_auth_hr_prod";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_PROD, bind_count: 33 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_PROD: &str = "projects_rd_social_audience_source_enf_noperm_prod";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_PROD, bind_count: 23 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_PROD: &str = "projects_rd_social_audience_source_enf_noperm_hr_prod";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_PROD, bind_count: 27 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_PROD: &str = "projects_rd_social_audience_source_enf_noperm_auth_prod";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_PROD, bind_count: 29 };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_PROD: &str = "projects_rd_social_audience_source_enf_noperm_auth_hr_prod";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_PROD: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_PROD: NativeReadStatement = NativeReadStatement { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_PROD, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_PROD, bind_count: 33 };
/// Closed fragment texts for the retired fam2 TypeScript fill renderers
/// (`selectProjectionFrom`, `staffProjectByRefHead`, `memberExistsSql`,
/// `taskMember`): every production instantiation is registered byte-exact
/// here and fetched by kind through the native bridge; the purchased and
/// scheduled predicate texts inside the audience predicate stay interpolated
/// by their owning TypeScript helpers at the caller. No binds: every alias
/// and user slot is a closed column expression in the registered text.
pub const RD_FRAGMENT_TASK_OWNER_HT: &str = "projects_rd_fragment_task_owner_ht";
const SQL_RD_FRAGMENT_TASK_OWNER_HT: &str = r#"EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id
      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))"#;
const READ_RD_FRAGMENT_TASK_OWNER_HT: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_TASK_OWNER_HT, sql: SQL_RD_FRAGMENT_TASK_OWNER_HT, bind_count: 0 };

pub const RD_FRAGMENT_TASK_MEMBER_HT: &str = "projects_rd_fragment_task_member_ht";
const SQL_RD_FRAGMENT_TASK_MEMBER_HT: &str = r#"EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id
      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)"#;
const READ_RD_FRAGMENT_TASK_MEMBER_HT: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_TASK_MEMBER_HT, sql: SQL_RD_FRAGMENT_TASK_MEMBER_HT, bind_count: 0 };

pub const RD_FRAGMENT_HANDOVER_P: &str = "projects_rd_fragment_handover_p";
const SQL_RD_FRAGMENT_HANDOVER_P: &str = r#"SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))"#;
const READ_RD_FRAGMENT_HANDOVER_P: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_HANDOVER_P, sql: SQL_RD_FRAGMENT_HANDOVER_P, bind_count: 0 };

pub const RD_FRAGMENT_HANDOVER_SOCIAL_STORIES: &str = "projects_rd_fragment_handover_social_stories";
const SQL_RD_FRAGMENT_HANDOVER_SOCIAL_STORIES: &str = r#"SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=social_stories.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))"#;
const READ_RD_FRAGMENT_HANDOVER_SOCIAL_STORIES: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_HANDOVER_SOCIAL_STORIES, sql: SQL_RD_FRAGMENT_HANDOVER_SOCIAL_STORIES, bind_count: 0 };

pub const RD_FRAGMENT_HANDOVER_HP: &str = "projects_rd_fragment_handover_hp";
const SQL_RD_FRAGMENT_HANDOVER_HP: &str = r#"SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=hp.company_id
          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)
            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))"#;
const READ_RD_FRAGMENT_HANDOVER_HP: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_HANDOVER_HP, sql: SQL_RD_FRAGMENT_HANDOVER_HP, bind_count: 0 };

pub const RD_FRAGMENT_SOCIAL_AUDIENCE_P: &str = "projects_rd_fragment_social_audience_p";
const SQL_RD_FRAGMENT_SOCIAL_AUDIENCE_P: &str = r#"SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))"#;
const READ_RD_FRAGMENT_SOCIAL_AUDIENCE_P: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_SOCIAL_AUDIENCE_P, sql: SQL_RD_FRAGMENT_SOCIAL_AUDIENCE_P, bind_count: 0 };

pub const RD_FRAGMENT_SOCIAL_AUDIENCE_SOCIAL_STORIES: &str = "projects_rd_fragment_social_audience_social_stories";
const SQL_RD_FRAGMENT_SOCIAL_AUDIENCE_SOCIAL_STORIES: &str = r#"SELECT 1 FROM staff_projects pr WHERE pr.id=social_stories.audience_id AND pr.company_id=social_stories.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))"#;
const READ_RD_FRAGMENT_SOCIAL_AUDIENCE_SOCIAL_STORIES: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_SOCIAL_AUDIENCE_SOCIAL_STORIES, sql: SQL_RD_FRAGMENT_SOCIAL_AUDIENCE_SOCIAL_STORIES, bind_count: 0 };

pub const RD_FRAGMENT_OWNER_MEMBER_AUDIENCE: &str = "projects_rd_fragment_owner_member_audience";
const SQL_RD_FRAGMENT_OWNER_MEMBER_AUDIENCE: &str = r#"(audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))"#;
const READ_RD_FRAGMENT_OWNER_MEMBER_AUDIENCE: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_OWNER_MEMBER_AUDIENCE, sql: SQL_RD_FRAGMENT_OWNER_MEMBER_AUDIENCE, bind_count: 0 };

pub const RD_FRAGMENT_OWNER_MEMBER_PR: &str = "projects_rd_fragment_owner_member_pr";
const SQL_RD_FRAGMENT_OWNER_MEMBER_PR: &str = r#"(pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))"#;
const READ_RD_FRAGMENT_OWNER_MEMBER_PR: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_OWNER_MEMBER_PR, sql: SQL_RD_FRAGMENT_OWNER_MEMBER_PR, bind_count: 0 };

pub const RD_FRAGMENT_AUDIENCE_HEAD: &str = "projects_rd_fragment_audience_head";
const SQL_RD_FRAGMENT_AUDIENCE_HEAD: &str = r#"(p.audience_kind IS DISTINCT FROM 'project' OR EXISTS(SELECT 1 FROM staff_projects audience_project
      WHERE audience_project.id=p.audience_id AND audience_project.company_id=p.company_id
      AND (audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))
      AND iam_role_allows(social_purchase_actor.role,p.company_id,'records.read')
      AND "#;
const READ_RD_FRAGMENT_AUDIENCE_HEAD: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_AUDIENCE_HEAD, sql: SQL_RD_FRAGMENT_AUDIENCE_HEAD, bind_count: 0 };

pub const RD_FRAGMENT_AUDIENCE_TAIL: &str = "projects_rd_fragment_audience_tail";
const SQL_RD_FRAGMENT_AUDIENCE_TAIL: &str = r#"))"#;
const READ_RD_FRAGMENT_AUDIENCE_TAIL: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_AUDIENCE_TAIL, sql: SQL_RD_FRAGMENT_AUDIENCE_TAIL, bind_count: 0 };

/// Closed fragment texts for the retired fam3 TypeScript fill renderers
/// (`projectPurchaseSourceHead` via `projectsClockCte`/`clockNowMsHead`/
/// `selectBodySql`, `nativeSourceIdentity` over `nativeSources`, and the
/// `recordRelevantExists` fill): every production instantiation is
/// registered byte-exact here and fetched by kind through the native
/// bridge. The purchased-capability predicate inside the task scope stays
/// interpolated by its owning commercial TypeScript helper at the caller.
/// No binds: every alias and id slot is a closed column expression.
pub const RD_FRAGMENT_TASK_PURCHASE_HEAD: &str = "projects_rd_fragment_task_purchase_head";
const SQL_RD_FRAGMENT_TASK_PURCHASE_HEAD: &str = r#"WITH project_task_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM staff_projects project_task CROSS JOIN project_task_clock WHERE "#;
const READ_RD_FRAGMENT_TASK_PURCHASE_HEAD: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_TASK_PURCHASE_HEAD, sql: SQL_RD_FRAGMENT_TASK_PURCHASE_HEAD, bind_count: 0 };

#[cfg(test)]
const SQL_RD_FRAGMENT_RECORD_SOURCES: &str = concat!(
    "SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects\n",
    " UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones\n",
    " UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs\n",
    " UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations\n",
    " UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs\n",
    " UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL",
);

pub const RD_FRAGMENT_RECORD_IDENTITY_RECORDS: &str = "projects_rd_fragment_record_identity_records";
const SQL_RD_FRAGMENT_RECORD_IDENTITY_RECORDS: &str = concat!(
        "SELECT 1 FROM (",
        "SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects\n",
        " UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones\n",
        " UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs\n",
        " UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations\n",
        " UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs\n",
        " UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL",
        ") project_source_identity WHERE project_source_identity.id=workspace_records.id"
    );
const READ_RD_FRAGMENT_RECORD_IDENTITY_RECORDS: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_RECORD_IDENTITY_RECORDS, sql: SQL_RD_FRAGMENT_RECORD_IDENTITY_RECORDS, bind_count: 0 };

pub const RD_FRAGMENT_RECORD_IDENTITY_STAFF: &str = "projects_rd_fragment_record_identity_staff";
const SQL_RD_FRAGMENT_RECORD_IDENTITY_STAFF: &str = concat!(
        "SELECT 1 FROM (",
        "SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects\n",
        " UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones\n",
        " UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs\n",
        " UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations\n",
        " UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs\n",
        " UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL",
        ") project_source_identity WHERE project_source_identity.id=staff_notifications.record_id"
    );
const READ_RD_FRAGMENT_RECORD_IDENTITY_STAFF: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_RECORD_IDENTITY_STAFF, sql: SQL_RD_FRAGMENT_RECORD_IDENTITY_STAFF, bind_count: 0 };

pub const RD_FRAGMENT_RECORD_IDENTITY_INBOX: &str = "projects_rd_fragment_record_identity_inbox";
const SQL_RD_FRAGMENT_RECORD_IDENTITY_INBOX: &str = concat!(
        "SELECT 1 FROM (",
        "SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects\n",
        " UNION ALL SELECT id,project_id,company_id,'milestone','projects.wbs',NULL::text FROM staff_project_milestones\n",
        " UNION ALL SELECT id,project_id,company_id,'work_log','projects.time',user_id FROM staff_project_work_logs\n",
        " UNION ALL SELECT id,project_id,company_id,'allocation','projects.costs',NULL::text FROM staff_project_cost_allocations\n",
        " UNION ALL SELECT id,project_id,company_id,'handoff','projects.handover',NULL::text FROM staff_project_handoffs\n",
        " UNION ALL SELECT id,project_id,company_id,'task','projects.tasks',NULL::text FROM staff_tasks WHERE project_id IS NOT NULL",
        ") project_source_identity WHERE project_source_identity.id=e.source_id"
    );
const READ_RD_FRAGMENT_RECORD_IDENTITY_INBOX: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_RECORD_IDENTITY_INBOX, sql: SQL_RD_FRAGMENT_RECORD_IDENTITY_INBOX, bind_count: 0 };

pub const RD_FRAGMENT_RECORD_RELEVANT_STAFF: &str = "projects_rd_fragment_record_relevant_staff";
const SQL_RD_FRAGMENT_RECORD_RELEVANT_STAFF: &str = r#"EXISTS(SELECT 1 FROM staff_tasks owned_task WHERE owned_task.id=staff_notifications.record_id AND owned_task.project_id IS NOT NULL)"#;
const READ_RD_FRAGMENT_RECORD_RELEVANT_STAFF: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_RECORD_RELEVANT_STAFF, sql: SQL_RD_FRAGMENT_RECORD_RELEVANT_STAFF, bind_count: 0 };

pub const RD_FRAGMENT_RECORD_RELEVANT_INBOX: &str = "projects_rd_fragment_record_relevant_inbox";
const SQL_RD_FRAGMENT_RECORD_RELEVANT_INBOX: &str = r#"EXISTS(SELECT 1 FROM staff_tasks owned_task WHERE owned_task.id=e.source_id AND owned_task.project_id IS NOT NULL)"#;
const READ_RD_FRAGMENT_RECORD_RELEVANT_INBOX: NativeReadStatement = NativeReadStatement { kind: RD_FRAGMENT_RECORD_RELEVANT_INBOX, sql: SQL_RD_FRAGMENT_RECORD_RELEVANT_INBOX, bind_count: 0 };
const READS: &[NativeReadStatement] = &[
    READ_FINAL_ROOT_MEMBERS,
    READ_FINAL_ROOT_PROJECTS,
    READ_TASK_ALERT_IMAGE,
    READ_TASK_ALERT_AUTHORITY,
    READ_ALERT_RECIPIENT_ASSIGNMENTS,
    READ_PURCHASE_SOURCE,
    READ_COMMAND_RECEIPT_OPERATION,
    READ_PROJECT_MEMBER_ROWS,
    READ_TASK_IMAGE,
    READ_ATTACHMENT_PROJECT_DESCRIPTOR,
    READ_ATTACHMENT_PROJECT_OWNER,
    READ_COLLABORATION_HOME_PROJECTS,
    READ_ASSIGNMENT_VERSION,
    READ_TASK_PROJECT_ID,
    READ_RD_PURCHASE_TARGET_MILESTONE,
    READ_RD_PURCHASE_TARGET_WORK_LOG,
    READ_RD_PURCHASE_TARGET_WORK_DATE,
    READ_RD_PURCHASE_TARGET_ALLOCATION,
    READ_RD_PURCHASE_TARGET_COST_LINE,
    READ_RD_PURCHASE_TARGET_HANDOFF,
    READ_RD_PURCHASE_ASSIGNMENT_AUTHORITY,
    READ_RD_METRIC_ASSIGNMENT_AUTHORITY,
    READ_RD_TASK_SOURCE,
    READ_RD_NATIVE_SOURCE_IDENTITY,
    READ_RD_OPTIONAL_PROJECT_REFERENCE,
    READ_RD_TASK_PRODUCT_ENTRY,
    READ_RD_RECORD_SOURCE_VISIBILITY,
    READ_RD_PACKAGE_OBLIGATIONS,
    READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_OPEN,
    READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS_FINANCE,
    READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS,
    READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_FINANCE,
    READ_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_NONE,
    READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_OPEN,
    READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS_FINANCE,
    READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS,
    READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_FINANCE,
    READ_RD_PEOPLE_EVALUATION_PROJECT_ROWS_NONE,
    READ_RD_EXEC_MILESTONE_SEARCH_OPEN,
    READ_RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY,
    READ_RD_EXEC_MILESTONE_SEARCH_OPEN_CURSOR,
    READ_RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY_CURSOR,
    READ_RD_EXEC_MILESTONE_SEARCH_ENFORCED,
    READ_RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY,
    READ_RD_EXEC_MILESTONE_SEARCH_ENFORCED_CURSOR,
    READ_RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY_CURSOR,
    READ_RD_EXEC_MILESTONE_READ_OPEN,
    READ_RD_EXEC_MILESTONE_READ_ENFORCED,
    READ_RD_EXEC_DEPENDENCY_SEARCH_OPEN,
    READ_RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY,
    READ_RD_EXEC_DEPENDENCY_SEARCH_OPEN_CURSOR,
    READ_RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY_CURSOR,
    READ_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED,
    READ_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY,
    READ_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_CURSOR,
    READ_RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY_CURSOR,
    READ_RD_EXEC_DEPENDENCY_READ_OPEN,
    READ_RD_EXEC_DEPENDENCY_READ_ENFORCED,
    READ_RD_EXEC_ACTUAL_HOURS_READ_OPEN,
    READ_RD_EXEC_ACTUAL_HOURS_READ_ENFORCED,
    READ_RD_EXEC_POSTED_COST_READ_OPEN,
    READ_RD_EXEC_POSTED_COST_READ_ENFORCED,
    READ_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN,
    READ_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY,
    READ_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_CURSOR,
    READ_RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY_CURSOR,
    READ_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED,
    READ_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY,
    READ_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_CURSOR,
    READ_RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY_CURSOR,
    READ_RD_EXEC_POSTED_COST_SEARCH_OPEN,
    READ_RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY,
    READ_RD_EXEC_POSTED_COST_SEARCH_OPEN_CURSOR,
    READ_RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY_CURSOR,
    READ_RD_EXEC_POSTED_COST_SEARCH_ENFORCED,
    READ_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY,
    READ_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_CURSOR,
    READ_RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY_CURSOR,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_HR,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH_HR,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR,
    READ_RD_EXEC_METRIC_PROJECTS_OPEN,
    READ_RD_EXEC_METRIC_PROJECTS_ENFORCED,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_DEFAULT,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_PROJECT,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OWNER,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OTHER,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER,
    READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_DEFAULT,
    READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_PROJECT,
    READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT,
    READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT,
    READ_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_DEFAULT,
    READ_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_MONTH,
    READ_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_PROJECT,
    READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT,
    READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH,
    READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT,
    READ_RD_EXEC_METRIC_POSTED_COST_OPEN_DEFAULT,
    READ_RD_EXEC_METRIC_POSTED_COST_OPEN_MONTH,
    READ_RD_EXEC_METRIC_POSTED_COST_OPEN_PROJECT,
    READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT,
    READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH,
    READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_AGE_BAND,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND,
    READ_RD_EXEC_METRIC_PROJECTS_ENFORCED_PROD,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_PROD,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_PROD,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_PROD,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_PROD,
    READ_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_PROD,
    READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_PROD,
    READ_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_PROD,
    READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_PROD,
    READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_PROD,
    READ_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_PROD,
    READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_PROD,
    READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_PROD,
    READ_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_PROD,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_PROD,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_PROD,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_PROD,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_PROD,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_PROD,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_PROD,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_PROD,
    READ_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_PROD,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_PROD,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_PROD,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_PROD,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_PROD,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_PROD,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_PROD,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_PROD,
    READ_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_PROD,
    READ_RD_FRAGMENT_TASK_OWNER_HT,
    READ_RD_FRAGMENT_TASK_MEMBER_HT,
    READ_RD_FRAGMENT_HANDOVER_P,
    READ_RD_FRAGMENT_HANDOVER_SOCIAL_STORIES,
    READ_RD_FRAGMENT_HANDOVER_HP,
    READ_RD_FRAGMENT_SOCIAL_AUDIENCE_P,
    READ_RD_FRAGMENT_SOCIAL_AUDIENCE_SOCIAL_STORIES,
    READ_RD_FRAGMENT_OWNER_MEMBER_AUDIENCE,
    READ_RD_FRAGMENT_OWNER_MEMBER_PR,
    READ_RD_FRAGMENT_AUDIENCE_HEAD,
    READ_RD_FRAGMENT_AUDIENCE_TAIL,
    READ_RD_FRAGMENT_TASK_PURCHASE_HEAD,
    READ_RD_FRAGMENT_RECORD_IDENTITY_RECORDS,
    READ_RD_FRAGMENT_RECORD_IDENTITY_STAFF,
    READ_RD_FRAGMENT_RECORD_IDENTITY_INBOX,
    READ_RD_FRAGMENT_RECORD_RELEVANT_STAFF,
    READ_RD_FRAGMENT_RECORD_RELEVANT_INBOX,
];

/// Whether a kind is an allow-listed owner read (never a write command).
pub fn is_read(kind: &str) -> bool {
    read_statement(kind).is_some()
}

/// Resolve an owner read kind to its planned statement.
pub fn read_statement(kind: &str) -> Option<&'static NativeReadStatement> {
    READS.iter().find(|statement| statement.kind == kind)
}

/// A planned owner write. Separate from the read registry above (whose
/// read-only invariant stays intact): these statements are planned by the
/// mounted `projects/command-plan` route's write branch and executed by the
/// caller on its own already-open unit at batch time (the Files command
/// batch ignores row counts, preserving the retired semantics exactly). No
/// SQL is ever accepted from the wire; an unknown kind or a bind-count
/// mismatch fails closed. The statement is holding-scoped (the route target
/// is the holding; the binds carry no company predicate, byte-identical to
/// the retired literal).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeWriteStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
}

/// Native successor of the TypeScript `ownerVersionStep` attachment version
/// step retired from `attachments-service-facts.ts`; three binds in
/// now/target-id/expected-version order.
pub const WRITE_ATTACHMENT_VERSION_STEP: &str = "projects_write_attachment_version_step";
const SQL_WRITE_ATTACHMENT_VERSION_STEP: &str =
    "UPDATE staff_projects SET version=version+1,updated_at=? WHERE id=? AND version=? AND company_id=?";
const WRITE_ATTACHMENT_VERSION_STEP_STATEMENT: NativeWriteStatement = NativeWriteStatement {
    kind: WRITE_ATTACHMENT_VERSION_STEP,
    sql: SQL_WRITE_ATTACHMENT_VERSION_STEP,
    bind_count: 4,
    scope: "company",
};

const WRITES: &[NativeWriteStatement] = &[WRITE_ATTACHMENT_VERSION_STEP_STATEMENT];

/// Whether a kind is an allow-listed owner write (never a read).
pub fn is_write(kind: &str) -> bool {
    write_statement(kind).is_some()
}

/// Resolve an allow-listed owner write kind. Any unregistered kind —
/// including every read/guard/lock kind — fails closed.
pub fn write_statement(kind: &str) -> Option<&'static NativeWriteStatement> {
    WRITES.iter().find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Canonical owner form of the universal projection head retired from the
    /// TypeScript read tail. The TS renderer `selectProjectionFrom` must
    /// reproduce this exact prefix; this crate records the native literal.
    fn projection_from_sql(columns: &str, relation: &str) -> String {
        format!("SELECT {columns} FROM {relation}")
    }

    #[test]
    fn read_plans_are_read_only_and_bounded() {
        assert!(READS.len() >= 13);
        for read in READS {
            let kind = read.kind;
            let upper = read.sql.to_ascii_uppercase();
            assert!(
                upper.starts_with("SELECT")
                    || upper.starts_with("WITH ")
                    || kind.starts_with("projects_rd_fragment_"),
                "{kind}"
            );
            assert!(!upper.contains("INSERT"), "{kind}");
            assert!(!upper.contains("UPDATE "), "{kind}");
            assert!(!upper.contains("DELETE"), "{kind}");
            assert!(!upper.contains("FOR UPDATE"), "{kind}");
            assert!(!upper.contains("FOR SHARE"), "{kind}");
            assert!(!upper.contains("LOCK TABLE"), "{kind}");
            assert_eq!(read.sql.matches('?').count(), read.bind_count, "{kind}");
            assert!(is_read(kind));
        }
        assert!(!is_read("projects_stmt_1"));
        assert!(read_statement("not_a_native_read").is_none());
    }

    #[test]
    fn final_root_statements_match_retired_typescript_literals() {
        assert_eq!(
            read_statement(RD_FINAL_ROOT_MEMBERS).expect("members").sql,
            "SELECT \"project_id\",\"user_id\",\"added_by\",\"created_at\" FROM staff_project_members WHERE EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=staff_project_members.project_id AND p.company_id=?)"
        );
        assert_eq!(
            read_statement(RD_FINAL_ROOT_PROJECTS).expect("projects").sql,
            "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"description\",\"owner_user_id\",\"version\",\"created_at\",\"updated_at\",\"lifecycle_status\" FROM staff_projects WHERE company_id=?"
        );
    }

    #[test]
    fn retired_read_statements_match_literals_and_binds() {
        let cases = [
            (
                RD_TASK_ALERT_IMAGE,
                "SELECT jsonb_build_object('task',to_jsonb(t),'project',(SELECT to_jsonb(p) FROM staff_projects p WHERE p.id=t.project_id AND p.company_id=t.company_id),'delegations',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM staff_task_delegations d WHERE d.task_id=t.id AND d.company_id=t.company_id),'approval',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(i),'steps',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM approval_steps s WHERE s.instance_id=i.id)) ORDER BY i.id) FROM approval_instances i WHERE i.record_type='task' AND i.record_id=t.id AND i.company_id=t.company_id),'origin',(SELECT jsonb_agg(jsonb_build_object('origin',to_jsonb(o),'post',to_jsonb(p)) ORDER BY o.post_id) FROM social_task_origins o LEFT JOIN social_posts p ON p.id=o.post_id WHERE o.task_id=t.id))::text image FROM staff_tasks t WHERE t.id=? AND t.company_id=?",
                2usize,
            ),
            (
                RD_ALERT_RECIPIENT_ASSIGNMENTS,
                "SELECT id,version FROM assignments WHERE user_id=? AND company_id=? AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(role,company_id,'records.read') ORDER BY id",
                2,
            ),
            (
                RD_PURCHASE_SOURCE,
                "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.owner_user_id FROM staff_projects p\n WHERE p.id=? AND p.company_id=?\n AND (NOT ?::boolean OR p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))",
                5,
            ),
            (
                RD_COMMAND_RECEIPT_OPERATION,
                "SELECT operation FROM command_receipts WHERE command_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?",
                3,
            ),
            (
                RD_PROJECT_MEMBER_ROWS,
                "SELECT user_id FROM staff_project_members WHERE project_id=? AND EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=staff_project_members.project_id AND p.company_id=?) ORDER BY user_id",
                2,
            ),
            (
                RD_TASK_IMAGE,
                "SELECT (to_jsonb(t)-'updated_at')::text image FROM staff_tasks t WHERE id=? AND company_id=?",
                2,
            ),
            (
                RD_ATTACHMENT_PROJECT_DESCRIPTOR,
                "SELECT company_id,branch_id AS branch_id,department_id AS department_id,version AS version FROM staff_projects WHERE id=? AND company_id=?",
                2,
            ),
            (
                RD_ATTACHMENT_PROJECT_OWNER,
                "SELECT p.company_id,p.branch_id,p.department_id,p.version,p.lifecycle_status,\n      CASE WHEN iam_same_person(p.owner_user_id,?,p.company_id) THEN 1 ELSE 0 END is_owner\n      FROM staff_projects p WHERE p.id=? AND p.company_id=? AND\n      (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))",
                5,
            ),
            (
                RD_COLLABORATION_HOME_PROJECTS,
                "SELECT p.id,p.title FROM staff_projects p WHERE p.company_id=?\n      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))\n      ORDER BY p.title,p.id LIMIT 100",
                3,
            ),
            (
                RD_ASSIGNMENT_VERSION,
                "SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=?",
                4,
            ),
            (
                RD_TASK_PROJECT_ID,
                "SELECT project_id FROM staff_tasks WHERE id=? AND company_id=?",
                2,
            ),
            (
                RD_OPTIONAL_PROJECT_REFERENCE,
                "SELECT (TRUE AND TRUE) allowed FROM (SELECT ?::text company_id) project_reference",
                1,
            ),
        ];
        for (kind, literal, binds) in cases {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql, literal, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
        }
    }

    #[test]
    fn purchase_and_identity_reads_match_retired_literals_and_binds() {
        let cases = [
            (
                RD_PURCHASE_TARGET_MILESTONE,
                "SELECT id,company_id,project_id FROM staff_project_milestones WHERE company_id=? AND id=?",
                2usize,
            ),
            (
                RD_PURCHASE_TARGET_WORK_LOG,
                "SELECT id,company_id,project_id,user_id FROM staff_project_work_logs WHERE company_id=? AND id=?",
                2,
            ),
            (
                RD_PURCHASE_TARGET_WORK_DATE,
                "SELECT id,company_id,project_id,user_id FROM staff_project_work_logs WHERE company_id=? AND project_id=? AND work_date=? AND iam_same_person(user_id,?,company_id)",
                4,
            ),
            (
                RD_PURCHASE_TARGET_ALLOCATION,
                "SELECT id,company_id,project_id,journal_line_id,created_by FROM staff_project_cost_allocations WHERE company_id=? AND id=?",
                2,
            ),
            (
                RD_PURCHASE_TARGET_COST_LINE,
                "SELECT id,company_id,project_id,journal_line_id,created_by FROM staff_project_cost_allocations WHERE company_id=? AND project_id=? AND journal_line_id=?",
                3,
            ),
            (
                RD_PURCHASE_TARGET_HANDOFF,
                "SELECT id,company_id,project_id,source_project_version,recipient_id,prepared_by FROM staff_project_handoffs WHERE company_id=? AND id=?",
                2,
            ),
        ];
        for (kind, literal, binds) in cases {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, literal, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
        }

        // The only SQL change in the authority pair is the permission literal
        // becoming the fourth positional bind; everything else is the exact
        // retired r23 render.
        let purchase = read_statement(RD_PURCHASE_ASSIGNMENT_AUTHORITY).expect("purchase authority");
        assert_eq!(purchase.bind_count, 7);
        assert!(purchase.sql.starts_with("SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_scope.company_id\n"));
        assert!(purchase.sql.contains("AND iam_role_allows(g.role,g.company_id,?)\n"));
        assert!(purchase.sql.ends_with("allowed FROM\n (SELECT ?::text company_id,?::text branch_id,?::text department_id) project_scope"));
        let metric = read_statement(RD_METRIC_ASSIGNMENT_AUTHORITY).expect("metric authority");
        assert_eq!(metric.bind_count, 7);
        assert!(metric.sql.contains("g.company_id=project_metric_scope.company_id\n"));
        assert!(metric.sql.ends_with("allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) project_metric_scope"));

        let task = read_statement(RD_TASK_SOURCE).expect("task source");
        assert_eq!(task.bind_count, 2);
        assert_eq!(
            task.sql,
            "SELECT id,company_id,branch_id,department_id,creator_user_id,assignee_user_id,project_id,template_id,schedule_id,state,version FROM staff_tasks WHERE id=? AND company_id=?"
        );

        let identity = read_statement(RD_NATIVE_SOURCE_IDENTITY).expect("native source identity");
        assert_eq!(identity.bind_count, 2);
        assert_eq!(identity.sql.len(), 746);
        assert!(identity.sql.starts_with("SELECT 1 FROM (SELECT id,id project_id,company_id,'project' kind,'projects.wbs' capability,NULL::text source_user_id FROM staff_projects\n"));
        assert!(identity.sql.ends_with(" WHERE id=? AND company_id=?"));
    }

    #[test]
    fn final_root_family_matches_the_owner_projection_renderer() {
        let cases = [
            (
                RD_FINAL_ROOT_MEMBERS,
                format!(
                    "{} WHERE EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=staff_project_members.project_id AND p.company_id=?)",
                    projection_from_sql(
                        "\"project_id\",\"user_id\",\"added_by\",\"created_at\"",
                        "staff_project_members",
                    )
                ),
                SQL_FINAL_ROOT_MEMBERS,
                2,
            ),
            (
                RD_FINAL_ROOT_PROJECTS,
                format!(
                    "{} WHERE company_id=?",
                    projection_from_sql(
                        "\"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"description\",\"owner_user_id\",\"version\",\"created_at\",\"updated_at\",\"lifecycle_status\"",
                        "staff_projects",
                    )
                ),
                SQL_FINAL_ROOT_PROJECTS,
                1,
            ),
        ];
        for (kind, rendered, expected, selects) in cases {
            assert_eq!(rendered, expected, "{kind}");
            assert_eq!(rendered.matches("SELECT ").count(), selects, "{kind}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{kind}");
            assert!(!upper.contains("UPDATE "), "{kind}");
            assert!(!upper.contains("DELETE"), "{kind}");
            assert!(!upper.contains("FOR UPDATE"), "{kind}");
            assert!(!upper.contains("LOCK TABLE"), "{kind}");
        }
    }

    /// Canonical owner form of the bare projection head retired from the r28,
    /// r29, r41 and evaluation-source TypeScript helpers. The TS renderer
    /// `selectBodySql` must reproduce each exact prefix; this crate records it.
    fn select_body_sql(body: &str) -> String {
        format!("SELECT {body}")
    }

    #[test]
    fn bare_select_body_matches_retired_owner_literals() {
        let cases = [
            (
                "assignment viewer head",
                select_body_sql("g.id assignment_id,g.user_id,g.role,"),
                "SELECT g.id assignment_id,g.user_id,g.role,",
            ),
            (
                "ordered image aggregate head",
                select_body_sql("jsonb_agg(to_jsonb(d) ORDER BY d.id)"),
                "SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id)",
            ),
            (
                "clock projection head",
                select_body_sql("floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms"),
                "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms",
            ),
            (
                "source identity columns",
                select_body_sql("id,project_id,company_id,"),
                "SELECT id,project_id,company_id,",
            ),
        ];
        for (name, rendered, expected) in cases {
            assert_eq!(rendered, expected, "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE "), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn task_product_entry_matches_the_retired_render() {
        let read = read_statement(RD_TASK_PRODUCT_ENTRY).expect("task product entry");
        assert_eq!(read.kind, "projects_rd_task_product_entry");
        assert_eq!(read.bind_count, 9);
        assert_eq!(read.sql.matches('?').count(), 9);
        assert_eq!(read.sql.len(), 11853);
        assert!(read.sql.starts_with("WITH project_entry_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms),\n  project_entry_viewer AS MATERIALIZED (SELECT g.id assignment_id,g.user_id,g.role,clock.now_ms FROM assignments g CROSS JOIN project_entry_clock clock\n  WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=? AND g.version=?\n"));
        assert!(read.sql.contains("SELECT t.title,t.state status FROM staff_tasks t JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id CROSS JOIN project_entry_viewer\n  WHERE t.id=? AND t.company_id=? AND EXISTS(SELECT 1 FROM staff_tasks project_task_record"));
        assert!(read.sql.ends_with("AND TRUE AND TRUE"));
    }
    #[test]
    fn record_source_visibility_matches_the_retired_render() {
        let read = read_statement(RD_RECORD_SOURCE_VISIBILITY).expect("record source visibility");
        assert_eq!(read.kind, "projects_rd_record_source_visibility");
        assert_eq!(read.bind_count, 7);
        assert_eq!(read.sql.matches('?').count(), 7);
        assert_eq!(read.sql.len(), 15940);
        assert!(read.sql.starts_with("SELECT EXISTS(WITH project_source_viewer AS MATERIALIZED (SELECT ?::text user_id,?::text assignment_id,?::text role,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)\n"));
        assert!(read.sql.contains("native.id=record.id AND native.company_id=record.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g"));
        assert!(read.sql.ends_with("allowed FROM (SELECT ?::text id,?::text company_id) record"));
    }
    #[test]
    fn package_obligations_matches_the_retired_render() {
        let read = read_statement(RD_PACKAGE_OBLIGATIONS).expect("package obligations");
        assert_eq!(read.kind, "projects_rd_package_obligations");
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.sql.len(), 6640);
        assert!(read.sql.starts_with("WITH scope AS(SELECT ?::text company_id,?::boolean is_base),\n  projects AS MATERIALIZED(SELECT p.* FROM staff_projects p,scope WHERE p.company_id=scope.company_id),\n  accepted AS MATERIALIZED(SELECT h.* FROM staff_project_handoffs h JOIN projects p ON p.id=h.project_id AND p.company_id=h.company_id\n  WHERE h.status='accepted'"));
        assert!(read.sql.contains("SELECT 'project' kind,p.id,p.version,p.lifecycle_status state,\n  p.lifecycle_status<>'completed' OR NOT EXISTS(SELECT 1 FROM accepted h WHERE h.project_id=p.id) pending FROM projects p,scope WHERE scope.is_base\n"));
        assert!(read.sql.ends_with("ORDER BY kind,id"));
    }

    #[test]
    fn people_evaluation_project_reads_match_the_retired_renders() {
        let cases = [
            (RD_PEOPLE_EVALUATION_PROJECT_IMAGE_OPEN, 409usize, 2usize),
            (RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS_FINANCE, 16329, 7),
            (RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS, 16330, 7),
            (RD_PEOPLE_EVALUATION_PROJECT_IMAGE_FINANCE, 16330, 7),
            (RD_PEOPLE_EVALUATION_PROJECT_IMAGE_NONE, 16331, 7),
            (RD_PEOPLE_EVALUATION_PROJECT_ROWS_OPEN, 498, 8),
            (RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS_FINANCE, 16418, 13),
            (RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS, 16419, 13),
            (RD_PEOPLE_EVALUATION_PROJECT_ROWS_FINANCE, 16419, 13),
            (RD_PEOPLE_EVALUATION_PROJECT_ROWS_NONE, 16420, 13),
        ];
        for (kind, len, binds) in cases {
            let read = read_statement(kind).expect("people evaluation read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
        }
        assert!(read_statement(RD_PEOPLE_EVALUATION_PROJECT_IMAGE_OPEN).unwrap().sql.contains("jsonb_build_object('visible',TRUE)"));
        assert!(read_statement(RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS_FINANCE).unwrap().sql.contains("AND TRUE AND EXISTS(SELECT 1 FROM assignments g"));
        assert!(read_statement(RD_PEOPLE_EVALUATION_PROJECT_IMAGE_NONE).unwrap().sql.contains("AND FALSE AND EXISTS(SELECT 1 FROM assignments g"));
        assert!(read_statement(RD_PEOPLE_EVALUATION_PROJECT_ROWS_OPEN).unwrap().sql.ends_with("AND TRUE ORDER BY evaluation_project.updated_at DESC LIMIT 100"));
        assert_eq!(READS.len(), 173);
    }

    #[test]
    fn exec_main_evidence_reads_match_the_retired_renders() {
        let cases = [
            (RD_EXEC_MILESTONE_SEARCH_OPEN, 998, 11),
            (RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY, 1174, 15),
            (RD_EXEC_MILESTONE_SEARCH_OPEN_CURSOR, 1024, 13),
            (RD_EXEC_MILESTONE_SEARCH_OPEN_QUERY_CURSOR, 1200, 17),
            (RD_EXEC_MILESTONE_SEARCH_ENFORCED, 2943, 14),
            (RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY, 3119, 18),
            (RD_EXEC_MILESTONE_SEARCH_ENFORCED_CURSOR, 2969, 16),
            (RD_EXEC_MILESTONE_SEARCH_ENFORCED_QUERY_CURSOR, 3145, 20),
            (RD_EXEC_MILESTONE_READ_OPEN, 986, 11),
            (RD_EXEC_MILESTONE_READ_ENFORCED, 2931, 14),
            (RD_EXEC_DEPENDENCY_SEARCH_OPEN, 1742, 10),
            (RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY, 2275, 13),
            (RD_EXEC_DEPENDENCY_SEARCH_OPEN_CURSOR, 1768, 12),
            (RD_EXEC_DEPENDENCY_SEARCH_OPEN_QUERY_CURSOR, 2301, 15),
            (RD_EXEC_DEPENDENCY_SEARCH_ENFORCED, 3687, 13),
            (RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY, 4220, 16),
            (RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_CURSOR, 3713, 15),
            (RD_EXEC_DEPENDENCY_SEARCH_ENFORCED_QUERY_CURSOR, 4246, 18),
            (RD_EXEC_DEPENDENCY_READ_OPEN, 1730, 10),
            (RD_EXEC_DEPENDENCY_READ_ENFORCED, 3675, 13),
            (RD_EXEC_ACTUAL_HOURS_READ_OPEN, 757, 12),
            (RD_EXEC_ACTUAL_HOURS_READ_ENFORCED, 2702, 15),
            (RD_EXEC_POSTED_COST_READ_OPEN, 1631, 11),
            (RD_EXEC_POSTED_COST_READ_ENFORCED, 4730, 17),
            (RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN, 764, 12),
            (RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY, 905, 15),
            (RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_CURSOR, 799, 14),
            (RD_EXEC_ACTUAL_HOURS_SEARCH_OPEN_QUERY_CURSOR, 940, 17),
            (RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED, 2709, 15),
            (RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY, 2850, 18),
            (RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_CURSOR, 2744, 17),
            (RD_EXEC_ACTUAL_HOURS_SEARCH_ENFORCED_QUERY_CURSOR, 2885, 20),
            (RD_EXEC_POSTED_COST_SEARCH_OPEN, 1618, 11),
            (RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY, 1770, 14),
            (RD_EXEC_POSTED_COST_SEARCH_OPEN_CURSOR, 1654, 13),
            (RD_EXEC_POSTED_COST_SEARCH_OPEN_QUERY_CURSOR, 1806, 16),
            (RD_EXEC_POSTED_COST_SEARCH_ENFORCED, 4717, 17),
            (RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY, 4869, 20),
            (RD_EXEC_POSTED_COST_SEARCH_ENFORCED_CURSOR, 4753, 19),
            (RD_EXEC_POSTED_COST_SEARCH_ENFORCED_QUERY_CURSOR, 4905, 22),

        ];
        for (kind, len, binds) in cases {
            let read = read_statement(kind).expect("exec main evidence read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
        }
        assert!(read_statement(RD_EXEC_MILESTONE_SEARCH_OPEN).unwrap().sql.contains("JOIN (SELECT * FROM staff_projects) p"));
        assert!(read_statement(RD_EXEC_MILESTONE_SEARCH_ENFORCED).unwrap().sql.contains("project_metric_owned"));
        assert!(read_statement(RD_EXEC_POSTED_COST_READ_ENFORCED).unwrap().sql.contains("finance.read"));
        assert!(read_statement(RD_EXEC_POSTED_COST_READ_OPEN).unwrap().sql.contains("j.journal_number"));
        assert_eq!(READS.len(), 173);
    }

    #[test]
    fn social_audience_reads_match_the_retired_renders() {
        let cases = [
            (RD_SOCIAL_AUDIENCE_OPTIONS_OPEN, 1580, 21usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_HR, 2659, 25usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH, 1826, 27usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH_HR, 2905, 31usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF, 2191, 22usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR, 3270, 26usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH, 2437, 28usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR, 3516, 32usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM, 2192, 22usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR, 3271, 26usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH, 2438, 28usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR, 3517, 32usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF, 2331, 23usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR, 3410, 27usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH, 2577, 29usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR, 3656, 33usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM, 2332, 23usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR, 3411, 27usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH, 2578, 29usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR, 3657, 33usize),
        ];
        for (kind, len, binds) in cases {
            let read = read_statement(kind).expect("social audience read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
        }
        assert!(read_statement(RD_SOCIAL_AUDIENCE_OPTIONS_OPEN).unwrap().sql.contains("SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock"));
        assert!(read_statement(RD_SOCIAL_AUDIENCE_OPTIONS_ENF).unwrap().sql.contains("AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id"));
        assert!(read_statement(RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM).unwrap().sql.contains("AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id"));
        assert!(read_statement(RD_SOCIAL_AUDIENCE_SOURCE_ENF).unwrap().sql.ends_with("AND p.id=?"));
        assert!(read_statement(RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH).unwrap().sql.contains("active_work_contexts"));
        assert!(read_statement(RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_HR).unwrap().sql.contains("s.kind='hr'"));
        assert_eq!(READS.len(), 173);
    }

    #[test]
    fn exec_metric_reads_match_the_retired_renders() {
        let cases = [
            (RD_EXEC_METRIC_PROJECTS_OPEN, 420, 9usize),
            (RD_EXEC_METRIC_PROJECTS_ENFORCED, 2365, 12usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_DEFAULT, 908, 10usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_PROJECT, 900, 10usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OWNER, 942, 10usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OTHER, 918, 10usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT, 2853, 13usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT, 2845, 13usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER, 2887, 13usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER, 2863, 13usize),
            (RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_DEFAULT, 1127, 9usize),
            (RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_PROJECT, 1117, 9usize),
            (RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT, 3072, 12usize),
            (RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT, 3062, 12usize),
            (RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_DEFAULT, 559, 9usize),
            (RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_MONTH, 609, 9usize),
            (RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_PROJECT, 556, 9usize),
            (RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT, 2504, 12usize),
            (RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH, 2554, 12usize),
            (RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT, 2501, 12usize),
        ];
        for (kind, len, binds) in cases {
            let read = read_statement(kind).expect("exec metric read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
        }
        assert!(read_statement(RD_EXEC_METRIC_PROJECTS_OPEN).unwrap().sql.contains("SELECT to_char(to_timestamp(p.created_at/1000.0)"));
        assert!(read_statement(RD_EXEC_METRIC_PROJECTS_ENFORCED).unwrap().sql.contains("project_metric_owned"));
        assert!(read_statement(RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OWNER).unwrap().sql.contains("COALESCE(h.legal_name,m.owner_user_id)"));
        assert!(read_statement(RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OTHER).unwrap().sql.contains("GROUP BY 1 ORDER BY 1 LIMIT 101"));
        assert!(read_statement(RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_PROJECT).unwrap().sql.contains("GROUP BY p.id"));
        assert!(read_statement(RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_MONTH).unwrap().sql.contains("substring(l.work_date::text,1,7)"));
        assert_eq!(READS.len(), 173);
    }

    #[test]
    fn attachment_version_write_is_allowlisted_and_byte_exact() {
        let statement = write_statement(WRITE_ATTACHMENT_VERSION_STEP).expect("registered owner write kind");
        assert_eq!(statement.kind, "projects_write_attachment_version_step");
        assert_eq!(
            statement.sql,
            "UPDATE staff_projects SET version=version+1,updated_at=? WHERE id=? AND version=? AND company_id=?"
        );
        assert_eq!(statement.sql.len(), 98);
        assert_eq!(statement.bind_count, 4);
        assert_eq!(statement.scope, "company");
        assert_eq!(statement.sql.matches('?').count(), 4);
        assert_eq!(WRITES.len(), 1);
        assert!(is_write(WRITE_ATTACHMENT_VERSION_STEP));
        // The registries stay disjoint: the write never resolves as a read,
        // and no read kind resolves as a write.
        assert!(!is_read(WRITE_ATTACHMENT_VERSION_STEP));
        assert!(read_statement(WRITE_ATTACHMENT_VERSION_STEP).is_none());
        assert!(write_statement(RD_TASK_ALERT_IMAGE).is_none());
        for forged in ["projects_write_unknown", "projects_rd_unknown", "planning_write_unknown", ""] {
            assert!(write_statement(forged).is_none(), "forged write kind must fail closed: {forged}");
        }
        assert_eq!(READS.len(), 173);
    }

    #[test]
    fn exec_metric_posted_cost_reads_match_the_retired_renders() {
        let cases = [
            (RD_EXEC_METRIC_POSTED_COST_OPEN_DEFAULT, 1402, 10usize),
            (RD_EXEC_METRIC_POSTED_COST_OPEN_MONTH, 1456, 10usize),
            (RD_EXEC_METRIC_POSTED_COST_OPEN_PROJECT, 1401, 10usize),
            (RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT, 4501, 16usize),
            (RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH, 4555, 16usize),
            (RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT, 4500, 16usize),
        ];
        for (kind, len, binds) in cases {
            let read = read_statement(kind).expect("exec metric posted-cost read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
        }
        assert!(read_statement(RD_EXEC_METRIC_POSTED_COST_OPEN_DEFAULT).unwrap().sql.contains("sum(a.amount_minor::numeric)::text"));
        assert!(read_statement(RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT).unwrap().sql.contains("project_metric_owned"));
        assert!(read_statement(RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT).unwrap().sql.contains("'finance.read'"));
        assert!(read_statement(RD_EXEC_METRIC_POSTED_COST_OPEN_MONTH).unwrap().sql.contains("substring(j.entry_date::text,1,7)"));
        assert!(read_statement(RD_EXEC_METRIC_POSTED_COST_OPEN_PROJECT).unwrap().sql.contains("GROUP BY p.id"));
        assert_eq!(READS.len(), 173);
    }

    #[test]
    fn exec_metric_overdue_age_band_reads_match_the_parameterized_renders() {
        let cases = [
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_AGE_BAND, 1117, 14usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND, 3062, 17usize),
        ];
        for (kind, len, binds) in cases {
            let read = read_statement(kind).expect("exec metric age-band read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            // The retired literal timestamp is fully parameterized: both CASE
            // arms (label + GROUP BY) carry ? slots, thresholds stay literal.
            assert_eq!(read.sql.matches("CASE WHEN ?-m.due_at<604800000").count(), 2, "{kind}");
            assert_eq!(read.sql.matches("WHEN ?-m.due_at<2592000000 THEN '8-30 days'").count(), 2, "{kind}");
            assert!(read.sql.contains("'0-7 days'"), "{kind}");
        }
        assert_eq!(READS.len(), 173);
    }
    #[test]
    fn exec_metric_prod_reads_match_the_retired_renders() {
        let cases = [
            (RD_EXEC_METRIC_PROJECTS_ENFORCED_PROD, 2366, 12usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_PROD, 2854, 13usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_PROD, 2846, 13usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_PROD, 2888, 13usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_PROD, 3063, 17usize),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_PROD, 2864, 13usize),
            (RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_PROD, 3073, 12usize),
            (RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_PROD, 3063, 12usize),
            (RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_PROD, 2505, 12usize),
            (RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_PROD, 2555, 12usize),
            (RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_PROD, 2502, 12usize),
            (RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_PROD, 4502, 16usize),
            (RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_PROD, 4556, 16usize),
            (RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_PROD, 4501, 16usize),
        ];
        for (kind, len, binds) in cases {
            let read = read_statement(kind).expect("exec metric prod read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.sql.matches("AND FALSE) p").count(), 1, "{kind}");
        }
        assert!(read_statement(RD_EXEC_METRIC_PROJECTS_ENFORCED_PROD).unwrap().sql.contains("project_metric_owned"));
        assert!(read_statement(RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_PROD).unwrap().sql.contains("CASE WHEN ?-m.due_at<604800000"));
        assert!(read_statement(RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_PROD).unwrap().sql.contains("'finance.read'"));
        assert_eq!(READS.len(), 173);
    }

    #[test]
    fn social_audience_options_prod_reads_match_the_retired_renders() {
        let cases = [
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_PROD, 2192, 22usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_PROD, 3271, 26usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_PROD, 2438, 28usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_PROD, 3517, 32usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_PROD, 2193, 22usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_PROD, 3272, 26usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_PROD, 2439, 28usize),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_PROD, 3518, 32usize),
        ];
        for (kind, len, binds) in cases {
            let read = read_statement(kind).expect("social audience options prod read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.sql.matches("AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read')").count(), 1, "{kind}");
        }
        assert!(read_statement(RD_SOCIAL_AUDIENCE_OPTIONS_ENF_PROD).unwrap().sql.contains("AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id"));
        assert!(read_statement(RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_PROD).unwrap().sql.contains("AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id"));
        assert_eq!(READS.len(), 173);
    }

    #[test]
    fn social_audience_source_prod_reads_match_the_retired_renders() {
        let cases = [
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_PROD, 2332, 23usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_PROD, 3411, 27usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_PROD, 2578, 29usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_PROD, 3657, 33usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_PROD, 2333, 23usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_PROD, 3412, 27usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_PROD, 2579, 29usize),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_PROD, 3658, 33usize),
        ];
        for (kind, len, binds) in cases {
            let read = read_statement(kind).expect("social audience source prod read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.sql.matches("AND FALSE AND iam_role_allows(?::text,p.company_id,'records.read')").count(), 1, "{kind}");
            assert!(read.sql.ends_with("AND p.id=?"), "{kind}");
        }
        assert!(read_statement(RD_SOCIAL_AUDIENCE_SOURCE_ENF_PROD).unwrap().sql.contains("AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id"));
        assert!(read_statement(RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_PROD).unwrap().sql.contains("AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id"));
        assert_eq!(READS.len(), 173);
    }


    #[test]
    fn fragment_reads_match_the_retired_renders() {
        use crate::read::adapters_canonical_read_heads::{
            purchase_source_head, record_native_identity, record_relevant_exists, select_body,
            staff_project_by_ref_head,
        };
        use crate::read::adapters_evaluation_read_sources::native_sources;
        use crate::read::adapters_project_read_projections::{
            handover_source, owner_or_member_column, social_audience, task_member, task_owner,
        };
        let cases = [
            (RD_FRAGMENT_TASK_OWNER_HT, 165usize),
            (RD_FRAGMENT_TASK_MEMBER_HT, 185),
            (RD_FRAGMENT_HANDOVER_P, 274),
            (RD_FRAGMENT_HANDOVER_SOCIAL_STORIES, 287),
            (RD_FRAGMENT_HANDOVER_HP, 275),
            (RD_FRAGMENT_SOCIAL_AUDIENCE_P, 237),
            (RD_FRAGMENT_SOCIAL_AUDIENCE_SOCIAL_STORIES, 263),
            (RD_FRAGMENT_OWNER_MEMBER_AUDIENCE, 194),
            (RD_FRAGMENT_OWNER_MEMBER_PR, 138),
            (RD_FRAGMENT_AUDIENCE_HEAD, 488),
            (RD_FRAGMENT_AUDIENCE_TAIL, 2),
            (RD_FRAGMENT_TASK_PURCHASE_HEAD, 192usize),
            (RD_FRAGMENT_RECORD_IDENTITY_RECORDS, 789),
            (RD_FRAGMENT_RECORD_IDENTITY_STAFF, 798),
            (RD_FRAGMENT_RECORD_IDENTITY_INBOX, 780),
            (RD_FRAGMENT_RECORD_RELEVANT_STAFF, 132),
            (RD_FRAGMENT_RECORD_RELEVANT_INBOX, 114),
        ];
        for (kind, len) in cases {
            let read = read_statement(kind).expect("fam2/fam3 fragment read");
            assert_eq!(read.kind, kind);
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.bind_count, 0, "{kind}");
        }
        assert_eq!(SQL_RD_FRAGMENT_TASK_OWNER_HT, task_owner("ht", "a.user_id"));
        assert_eq!(SQL_RD_FRAGMENT_TASK_MEMBER_HT, task_member("ht", "a.user_id"));
        assert_eq!(SQL_RD_FRAGMENT_HANDOVER_P, handover_source("p", "a.user_id"));
        assert_eq!(SQL_RD_FRAGMENT_HANDOVER_SOCIAL_STORIES, handover_source("social_stories", "a.user_id"));
        assert_eq!(SQL_RD_FRAGMENT_HANDOVER_HP, handover_source("hp", "a.user_id"));
        assert_eq!(SQL_RD_FRAGMENT_SOCIAL_AUDIENCE_P, social_audience("p"));
        assert_eq!(SQL_RD_FRAGMENT_SOCIAL_AUDIENCE_SOCIAL_STORIES, social_audience("social_stories"));
        assert_eq!(SQL_RD_FRAGMENT_OWNER_MEMBER_AUDIENCE, owner_or_member_column("audience_project", "social_purchase_actor.user_id", "m", "id", ""));
        assert_eq!(SQL_RD_FRAGMENT_OWNER_MEMBER_PR, owner_or_member_column("pr", "a.user_id", "pm", "id", "\n        "));
        assert_eq!(SQL_RD_FRAGMENT_AUDIENCE_HEAD, format!("(p.audience_kind IS DISTINCT FROM 'project' OR EXISTS({}\n      AND {}\n      AND iam_role_allows(social_purchase_actor.role,p.company_id,'records.read')\n      AND ", staff_project_by_ref_head("1", "audience_project", "p.audience_id", "p.company_id", "\n      ", " "), owner_or_member_column("audience_project", "social_purchase_actor.user_id", "m", "id", "")));
        assert_eq!(SQL_RD_FRAGMENT_AUDIENCE_TAIL, "))");
        // Fam3: the retired TS fill renders, rebuilt through the Rust
        // canonical-head renderers over the same JSON contracts.
        assert_eq!(
            SQL_RD_FRAGMENT_TASK_PURCHASE_HEAD,
            purchase_source_head(
                &format!(
                    "WITH project_task_clock AS MATERIALIZED ({})",
                    select_body("floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms")
                ),
                "1",
                "project_task",
                "project_task_clock",
            )
        );
        assert_eq!(SQL_RD_FRAGMENT_RECORD_SOURCES, native_sources());
        assert_eq!(SQL_RD_FRAGMENT_RECORD_IDENTITY_RECORDS, record_native_identity(native_sources(), "project_source_identity", "project_source_identity.id=workspace_records.id"));
        assert_eq!(SQL_RD_FRAGMENT_RECORD_IDENTITY_STAFF, record_native_identity(native_sources(), "project_source_identity", "project_source_identity.id=staff_notifications.record_id"));
        assert_eq!(SQL_RD_FRAGMENT_RECORD_IDENTITY_INBOX, record_native_identity(native_sources(), "project_source_identity", "project_source_identity.id=e.source_id"));
        assert_eq!(SQL_RD_FRAGMENT_RECORD_RELEVANT_STAFF, record_relevant_exists("staff_notifications.record_id"));
        assert_eq!(SQL_RD_FRAGMENT_RECORD_RELEVANT_INBOX, record_relevant_exists("e.source_id"));
        assert_eq!(READS.len(), 173);
    }

}
