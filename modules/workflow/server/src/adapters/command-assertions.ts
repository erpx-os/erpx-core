import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {nativeWorkflowWrite} from './native-workflow-write';
const WORK_CONTEXT_CONDITION = 'EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)';
const ASSIGNMENT_VERSION_CONDITION = 'EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=? AND a.user_id=? AND a.role=? AND a.company_id=?\n' +
  '         AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n' +
  "         AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?))\n" +
  '         AND EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status=\'active\')\n' +
  '         AND (a.scope_kind=\'holding\' OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status=\'active\'\n' +
  '           AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status=\'active\')))))';
const ROUTE_CHECK_CONDITIONS: readonly string[] = [
  'EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND version=?)',
  'EXISTS(SELECT 1 FROM (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status=\'active\')',
  'EXISTS(SELECT 1 FROM (SELECT "department_id","company_id","person_id","version","updated_by","updated_at" FROM department_heads) h JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n ON n.id=h.department_id WHERE h.department_id=? AND h.company_id=? AND h.version=? AND n.status=\'active\')',
  'EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status=\'active\')',
];
const ASSERTION_CONDITIONS: Readonly<Record<string, string>> = {
  'route-check.department-policy-version': ROUTE_CHECK_CONDITIONS[0],
  'route-check.staff-engagement-version-company-active': ROUTE_CHECK_CONDITIONS[1],
  'route-check.department-head': ROUTE_CHECK_CONDITIONS[2],
  'route-check.staff-engagement-version-active': ROUTE_CHECK_CONDITIONS[3],
  'override-independent': 'NOT iam_same_person(?, ?, ?) AND (?::text IS NULL OR NOT iam_same_person(?, ?, ?)) AND NOT EXISTS(SELECT 1 FROM approval_steps s WHERE s.instance_id=? AND s.ordinal<? AND s.state=\'approved\' AND iam_same_person(s.approver_user_id,?,?))',
  'asset-attachment-owner-version': 'EXISTS(SELECT 1 FROM operational_assets WHERE id=? AND company_id=? AND version=?)',
  'work-context': WORK_CONTEXT_CONDITION,
  'assignment-version': ASSIGNMENT_VERSION_CONDITION,
  'sales-price-list-active': 'EXISTS(SELECT 1 FROM sales_price_lists WHERE id=? AND company_id=? AND version=? AND status=\'active\' AND valid_from<=? AND valid_until>=?)',
  'collaboration.messaging_room_access_guard': 'EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=? AND r.company_id=? AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS ' +
    'NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ' +
    '((r.organization_node_id IS NULL AND ((r.kind IN (\'direct\',\'group\') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind=\'channel\' ' +
    'AND EXISTS(SELECT 1 FROM messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE ' +
    'm.room_id=r.id AND m.user_id=?))))) OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND ' +
    'n.company_id=r.company_id AND n.status=\'active\' AND EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE ' +
    'op.company_id=n.company_id AND op.user_id=? AND op.status=\'active\' AND op.merged_into_id IS NULL\n    AND oe.status=\'active\' AND oe.start_date<=to_char(current_timestamp AT TIME ' +
    'ZONE \'UTC\',\'YYYY-MM-DD\') AND (oe.end_date IS NULL OR oe.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\'))\n    AND (SELECT count(*) FROM hr_engagements other ' +
    'WHERE other.person_id=op.id AND other.company_id=op.company_id AND other.status=\'active\' AND other.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND ' +
    '(other.end_date IS NULL OR other.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\')))=1\n    AND (n.kind=\'company\' OR (n.kind=\'branch\' AND oe.branch_id=n.id) OR ' +
    '(n.kind=\'department\' AND oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL ' +
    'AND oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))))))',
  'collaboration.messaging_member_access_guard': 'EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)',
  'collaboration.messaging_team_member_access_guard': 'EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM messaging_team_members WHERE team_id=? AND user_id=?)',
  'collaboration.messaging_team_owner_guard': 'EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=?)',
  'collaboration.messaging_file_guard': 'EXISTS(SELECT 1 FROM messaging_files WHERE id=? AND room_id=? AND created_by=? AND message_id IS NULL)',
  'collaboration.social_source_published_guard': 'EXISTS(SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.version=? AND p.state=\'published\' AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND ' +
    'a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS ' +
    'NOT NULL AND a.scope_kind=\'department\' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind=\'holding\'\n      OR ' +
    '(a.scope_kind=\'branch\' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind=\'department\' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND ' +
    'n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN (\'company\',\'branch\',\'department\')\n    OR ' +
    '(p.audience_kind=\'participants\' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind=\'team\' AND ' +
    'EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT ' +
    'mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind=\'project\' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND ' +
    'pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ' +
    ') \n  AND (p.purpose<>\'handover\' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT "post_id","ordinal","source_kind","source_id" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n    ' +
    '  (hs.source_kind=\'staff_task\' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM ' +
    '(SELECT "post_id","task_id","source_version","source_hash","ai_draft_id","created_by","created_at" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND ' +
    '(iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations ' +
    'hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status=\'active\'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND ' +
    'hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM ' +
    'staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM ' +
    'staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR ' +
    'EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE ' +
    'value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type=\'task\' AND ai.record_id=ht.id AND ' +
    'ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,\'[]\'))) ' +
    'participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind=\'staff_project\' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE ' +
    'hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM ' +
    'staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ' +
    'ps.source_kind=\'pms_record\'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name ' +
    'property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT ' +
    't.id,t.property_id,\'transfer\',jsonb_build_object(\'state\',t.state,\'recordedBy\',t.recorded_by,\n    ' +
    '\'guestAccountId\',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON ' +
    'p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,\'correction\',jsonb_build_object(\'state\',c.status,\'requestedBy\',c.requested_by,\n    ' +
    '\'guestAccountId\',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON ' +
    'p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE ' +
    'pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM ' +
    'clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND ' +
    'pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND ' +
    '(pa.scope_kind=\'holding\' OR (pa.scope_kind=\'branch\' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND ' +
    'pn.company_id=pr.company_id AND pn.status=\'active\')\n    AND (iam_role_allows(pa.role,pa.company_id,\'pms.read\') OR (iam_role_allows(pa.role,pa.company_id,\'finance.read\') AND ' +
    'pr.kind IN (\'guest_account\',\'transfer\'))) AND (\n      (pr.kind IN (\'room\',\'task\',\'block\') AND (iam_role_allows(pa.role,pa.company_id,\'pms.housekeeping\') OR ' +
    'iam_role_allows(pa.role,pa.company_id,\'pms.inspect\') OR iam_role_allows(pa.role,pa.company_id,\'pms.maintenance\')))\n      OR (pr.kind IN (\'stay\',\'reservation\') AND ' +
    '(iam_role_allows(pa.role,pa.company_id,\'pms.frontdesk\') OR iam_role_allows(pa.role,pa.company_id,\'pms.reservations\') OR iam_role_allows(pa.role,pa.company_id,\'pms.cashier\')))\n     ' +
    ' OR (pr.kind=\'guest_account\' AND (iam_role_allows(pa.role,pa.company_id,\'pms.cashier\') OR iam_role_allows(pa.role,pa.company_id,\'pms.reports\')))\n      OR (pr.kind IN ' +
    '(\'refund\',\'correction\') AND (iam_role_allows(pa.role,pa.company_id,\'pms.approve\') OR (iam_role_allows(pa.role,pa.company_id,\'pms.cashier\') AND ' +
    'pr.data->>\'requestedBy\'=pa.user_id)))\n      OR (pr.kind=\'transfer\' AND (iam_role_allows(pa.role,pa.company_id,\'finance.approve\') OR ' +
    '(iam_role_allows(pa.role,pa.company_id,\'pms.cashier\') AND pr.data->>\'recordedBy\'=pa.user_id)))\n      OR (pr.kind=\'shift\' AND (iam_role_allows(pa.role,pa.company_id,\'pms.approve\') ' +
    'OR iam_role_allows(pa.role,pa.company_id,\'pms.audit\') OR (iam_role_allows(pa.role,pa.company_id,\'pms.cashier\') AND pr.data->>\'userId\'=pa.user_id)))\n      OR (pr.kind=\'night\' AND ' +
    '(iam_role_allows(pa.role,pa.company_id,\'pms.audit\') OR iam_role_allows(pa.role,pa.company_id,\'pms.reports\')))\n    ))))))',
  'collaboration.attachment_social_post_version_guard': 'EXISTS(SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND version=? AND state=\'published\')',
  'collaboration.attachment_social_draft_version_guard': 'EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND company_id=? AND version=?)',
  'collaboration.attachment_messaging_room_version_guard': 'EXISTS(SELECT 1 FROM messaging_rooms WHERE id=? AND company_id=? AND version=?)',
  'collaboration.social_agent_failed_reply_guard': 'EXISTS(SELECT 1 FROM social_agent_replies WHERE id=? AND state=\'failed\')',
  'collaboration.social_agent_current_lease_guard': 'EXISTS(SELECT 1 FROM social_agent_replies WHERE id=? AND state=\'running\' AND lease_token=? AND lease_until>?)',
  'collaboration.social_task_ai_draft_guard': 'EXISTS(SELECT 1 FROM social_ai_drafts WHERE id=? AND actor_id=? AND post_id=? AND source_hash=? AND source_version=? AND state=\'ready\' AND kind=\'task\' AND expires_at>?)',
  'collaboration.social_home_team_audience_guard': 'EXISTS(SELECT 1 FROM messaging_teams t JOIN messaging_team_members m ON m.team_id=t.id WHERE t.id=? AND t.company_id=? AND NOT t.organization_managed AND m.user_id=?)',
  'collaboration.social_home_draft_version_guard': 'EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND version=? AND published_post_id IS NULL)',
  'collaboration.social_home_comment_author_guard': 'EXISTS(SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND author_id=? AND author_kind=\'person\' AND state=\'published\' AND version=?)',
  'collaboration.social_home_comment_removal_guard': 'EXISTS(SELECT 1 FROM social_comments c WHERE c.id=? AND c.post_id=? AND c.state=\'published\' AND c.version=? AND (c.author_id=? OR EXISTS(SELECT 1 FROM social_agent_replies r WHERE r.post_id=c.post_id AND r.actor_id=? AND (\'reply-\' || r.id)=c.id AND r.state=\'completed\')))',
  'collaboration.social_home_edit_upload_guard': 'EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND company_id=? AND edit_post_id=? AND edit_post_version=? AND edit_saved_version IS NULL AND cancelled_at IS NULL)',
  'collaboration.social_home_comment_upload_guard': 'EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND comment_parent_post_id=? AND published_comment_id IS NULL AND cancelled_at IS NULL)',
  'collaboration.social_home_parent_comment_guard': 'EXISTS(SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND state=\'published\')',
  'collaboration.messaging_attachment_guard.16': 'EXISTS(SELECT 1 FROM (SELECT r.id,r.company_id,jsonb_build_object(\'room\',to_jsonb(r)-ARRAY[\'version\',\'last_seq\'],\'members\',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM ' +
    'messaging_room_members m WHERE m.room_id=r.id),\'team\',(SELECT to_jsonb(t)-\'version\' FROM messaging_teams t WHERE t.id=r.team_id AND ' +
    't.company_id=r.company_id),\'teamMembers\',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM ' +
    'messaging_rooms r WHERE r.id=? AND r.company_id=?) message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND ' +
    'r.company_id=message_file_source.company_id AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND ' +
    'a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id ' +
    'IS NULL AND ((r.kind IN (\'direct\',\'group\') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind=\'channel\' AND EXISTS(SELECT 1 FROM ' +
    'messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) ' +
    'OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status=\'active\' AND ' +
    'EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND ' +
    'op.status=\'active\' AND op.merged_into_id IS NULL\n    AND oe.status=\'active\' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND (oe.end_date IS NULL ' +
    'OR oe.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND ' +
    'other.company_id=op.company_id AND other.status=\'active\' AND other.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND (other.end_date IS NULL OR ' +
    'other.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\')))=1\n    AND (n.kind=\'company\' OR (n.kind=\'branch\' AND oe.branch_id=n.id) OR (n.kind=\'department\' AND ' +
    'oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND ' +
    'oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))) AND EXISTS(SELECT 1 ' +
    'FROM company_feature_rollouts f WHERE f.company_id=message_file_source.company_id AND f.module_id=\'collaboration\' AND (CASE WHEN f.module_id=\'legal\' THEN f.rollout_state IN ' +
    '(\'pilot\',\'available\') AND FALSE ELSE (f.rollout_state=\'pilot\' OR (f.rollout_state=\'available\' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text ' +
    'branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND ' +
    'g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ' +
    'iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND ' +
    'g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE ' +
    'role.id=g.role AND role.company_id IN (\'*\',g.company_id) AND role.status=\'active\' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM ' +
    'iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND ' +
    'user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))',
  'collaboration.messaging_attachment_guard.20': 'EXISTS(SELECT 1 FROM (SELECT r.id,r.company_id,jsonb_build_object(\'room\',to_jsonb(r)-ARRAY[\'version\',\'last_seq\'],\'members\',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM ' +
    'messaging_room_members m WHERE m.room_id=r.id),\'team\',(SELECT to_jsonb(t)-\'version\' FROM messaging_teams t WHERE t.id=r.team_id AND ' +
    't.company_id=r.company_id),\'teamMembers\',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM ' +
    'messaging_rooms r WHERE r.id=? AND r.company_id=?) message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND ' +
    'r.company_id=message_file_source.company_id AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND ' +
    'a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id ' +
    'IS NULL AND ((r.kind IN (\'direct\',\'group\') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind=\'channel\' AND EXISTS(SELECT 1 FROM ' +
    'messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) ' +
    'OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status=\'active\' AND ' +
    'EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND ' +
    'op.status=\'active\' AND op.merged_into_id IS NULL\n    AND oe.status=\'active\' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND (oe.end_date IS NULL ' +
    'OR oe.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND ' +
    'other.company_id=op.company_id AND other.status=\'active\' AND other.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND (other.end_date IS NULL OR ' +
    'other.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\')))=1\n    AND (n.kind=\'company\' OR (n.kind=\'branch\' AND oe.branch_id=n.id) OR (n.kind=\'department\' AND ' +
    'oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND ' +
    'oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))) AND EXISTS(SELECT 1 ' +
    'FROM company_feature_rollouts f WHERE f.company_id=message_file_source.company_id AND f.module_id=\'collaboration\' AND (CASE WHEN f.module_id=\'legal\' THEN f.rollout_state IN ' +
    '(\'pilot\',\'available\') AND FALSE ELSE (f.rollout_state=\'pilot\' OR (f.rollout_state=\'available\' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text ' +
    'branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND ' +
    'g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ' +
    'iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND ' +
    'g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE ' +
    'role.id=g.role AND role.company_id IN (\'*\',g.company_id) AND role.status=\'active\' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM ' +
    'iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND ' +
    'user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT ' +
    '"company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", ' +
    '"preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ' +
    'ON p.id=s.person_id AND p.company_id=s.company_id AND p.status=\'active\' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", ' +
    '"worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", ' +
    '"pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status=\'active\' WHERE ' +
    's.company_id=? AND s.kind=\'hr\' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND ' +
    'iam_same_person(p.user_id,?,s.company_id))))',
  'collaboration.messaging_attachment_guard.22': 'EXISTS(SELECT 1 FROM (SELECT r.id,r.company_id,jsonb_build_object(\'room\',to_jsonb(r)-ARRAY[\'version\',\'last_seq\'],\'members\',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM ' +
    'messaging_room_members m WHERE m.room_id=r.id),\'team\',(SELECT to_jsonb(t)-\'version\' FROM messaging_teams t WHERE t.id=r.team_id AND ' +
    't.company_id=r.company_id),\'teamMembers\',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM ' +
    'messaging_rooms r WHERE r.id=? AND r.company_id=?) message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND ' +
    'r.company_id=message_file_source.company_id AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND ' +
    'a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id ' +
    'IS NULL AND ((r.kind IN (\'direct\',\'group\') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind=\'channel\' AND EXISTS(SELECT 1 FROM ' +
    'messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) ' +
    'OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status=\'active\' AND ' +
    'EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND ' +
    'op.status=\'active\' AND op.merged_into_id IS NULL\n    AND oe.status=\'active\' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND (oe.end_date IS NULL ' +
    'OR oe.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND ' +
    'other.company_id=op.company_id AND other.status=\'active\' AND other.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND (other.end_date IS NULL OR ' +
    'other.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\')))=1\n    AND (n.kind=\'company\' OR (n.kind=\'branch\' AND oe.branch_id=n.id) OR (n.kind=\'department\' AND ' +
    'oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND ' +
    'oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))) AND EXISTS(SELECT 1 ' +
    'FROM company_feature_rollouts f WHERE f.company_id=message_file_source.company_id AND f.module_id=\'collaboration\' AND (CASE WHEN f.module_id=\'legal\' THEN f.rollout_state IN ' +
    '(\'pilot\',\'available\') AND FALSE ELSE (f.rollout_state=\'pilot\' OR (f.rollout_state=\'available\' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text ' +
    'branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND ' +
    'g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ' +
    'iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND ' +
    'g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE ' +
    'role.id=g.role AND role.company_id IN (\'*\',g.company_id) AND role.status=\'active\' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM ' +
    'iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND ' +
    'user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE ' +
    'c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM ' +
    'clock_timestamp())*1000)::bigint)))',
  'collaboration.messaging_attachment_guard.26': 'EXISTS(SELECT 1 FROM (SELECT r.id,r.company_id,jsonb_build_object(\'room\',to_jsonb(r)-ARRAY[\'version\',\'last_seq\'],\'members\',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM ' +
    'messaging_room_members m WHERE m.room_id=r.id),\'team\',(SELECT to_jsonb(t)-\'version\' FROM messaging_teams t WHERE t.id=r.team_id AND ' +
    't.company_id=r.company_id),\'teamMembers\',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM ' +
    'messaging_rooms r WHERE r.id=? AND r.company_id=?) message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND ' +
    'r.company_id=message_file_source.company_id AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND ' +
    'a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id ' +
    'IS NULL AND ((r.kind IN (\'direct\',\'group\') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind=\'channel\' AND EXISTS(SELECT 1 FROM ' +
    'messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) ' +
    'OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status=\'active\' AND ' +
    'EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND ' +
    'op.status=\'active\' AND op.merged_into_id IS NULL\n    AND oe.status=\'active\' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND (oe.end_date IS NULL ' +
    'OR oe.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND ' +
    'other.company_id=op.company_id AND other.status=\'active\' AND other.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND (other.end_date IS NULL OR ' +
    'other.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\')))=1\n    AND (n.kind=\'company\' OR (n.kind=\'branch\' AND oe.branch_id=n.id) OR (n.kind=\'department\' AND ' +
    'oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND ' +
    'oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))) AND EXISTS(SELECT 1 ' +
    'FROM company_feature_rollouts f WHERE f.company_id=message_file_source.company_id AND f.module_id=\'collaboration\' AND (CASE WHEN f.module_id=\'legal\' THEN f.rollout_state IN ' +
    '(\'pilot\',\'available\') AND FALSE ELSE (f.rollout_state=\'pilot\' OR (f.rollout_state=\'available\' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text ' +
    'branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND ' +
    'g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ' +
    'iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND ' +
    'g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE ' +
    'role.id=g.role AND role.company_id IN (\'*\',g.company_id) AND role.status=\'active\' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM ' +
    'iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND ' +
    'user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE ' +
    'c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM ' +
    'clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN ' +
    '(SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", ' +
    '"merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status=\'active\' AND p.merged_into_id IS NULL JOIN (SELECT ' +
    '"id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", ' +
    '"version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND ' +
    'e.company_id=p.company_id AND e.status=\'active\' WHERE s.company_id=? AND s.kind=\'hr\' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM ' +
    'clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))))',
  'crm.crm_guard_attachment_account_version': 'EXISTS(SELECT 1 FROM crm_accounts account\n    WHERE account.id=? AND account.company_id=? AND account.version=? AND (?::text IS NULL OR account.creat' +
    'ed_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::te' +
    'xt IS NULL OR lead.department_id=?))))',
  'crm.crm_guard_attachment_opportunity_version': 'EXISTS(SELECT 1 FROM crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id\n      WHERE o.id=? AND l.company_id=? AND o.version=? AND l.owner_id=?\n ' +
    '       AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?)\n        AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","rol' +
    'e","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source' +
    '_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","cre' +
    'ated_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id J' +
    'OIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person' +
    '_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_' +
    'engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=l.owner_id AND iam_assignment_active(a.' +
    'id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp' +
    '())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,\'commerce.sales\') AND iam_role_allows(a.role,a.company_id,\'commerce.read\') AND (a.scope' +
    '_kind=\'holding\' OR (a.scope_kind=\'branch\' AND a.scope_node_id=l.branch_id) OR (a.scope_kind=\'department\' AND a.scope_node_id=l.department_id)) A' +
    'ND p.status=\'active\' AND p.merged_into_id IS NULL AND e.status=\'active\' AND e.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM' +
    '-DD\') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\'))))',
  'crm.crm_guard_attachment_file_authority': '(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_file_scope.company_id\n    AND iam_assignmen' +
    't_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM' +
    ' clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'commerce.sales\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind' +
    '=\'branch\' AND g.scope_node_id=crm_file_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=crm_file_scope.department_id)) FROM (SELEC' +
    'T ?::text company_id,?::text branch_id,?::text department_id) crm_file_scope)',
  'crm.crm_guard_attachment_file_account_source': '(SELECT jsonb_build_object(\'account\',to_jsonb(account)-\'version\'-\'updated_at\',\'native\',native.witness)::text\n FROM crm_accounts account JOIN ' +
    '(SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id' +
    ',account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON cust' +
    'omer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind=\'customer\' WHERE account.finance_party_id IS NULL OR c' +
    'ustomer.id IS NOT NULL) native ON native.id=account.id AND native.company_id=account.company_id\n WHERE account.id=? AND account.company_id=? AND (?::' +
    'text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AN' +
    'D lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?))))::jsonb=?::jsonb',
  'crm.crm_guard_attachment_file_opportunity_source': '(SELECT jsonb_build_object(\'opportunity\',to_jsonb(opportunity)-\'version\'-\'updated_at\',\'lead\',to_jsonb(lead)-\'version\'-\'updated_at\',\'nativ' +
    'e\',native.witness)::text\n FROM crm_opportunities opportunity JOIN crm_leads lead ON lead.id=opportunity.lead_id JOIN (SELECT lead.id,lead.company_id' +
    ',lead.branch_id,lead.department_id,jsonb_build_object(\'lead\',lead.witness,\'opportunity\',jsonb_build_array(opportunity.id,opportunity.lead_id,oppor' +
    'tunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),\'quote\',to_jsonb(quote),\'sale\',to_js' +
    'onb(sale),\'reservation\',to_jsonb(reservation)) witness\n FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,\n jsonb_build_objec' +
    't(\'lead\',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),\'account\',js' +
    'onb_build_array(account.id,account.company_id,account.kind,account.created_by),\'contact\',jsonb_build_array(contact.id,contact.company_id,contact.acc' +
    'ount_id,contact.created_by),\'customer\',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness\n FROM crm_leads lead JOIN crm_acco' +
    'unts account ON account.id=lead.account_id AND account.company_id=lead.company_id\n JOIN crm_contacts contact ON contact.id=lead.contact_id AND contac' +
    't.account_id=account.id AND contact.company_id=lead.company_id\n LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON custome' +
    'r.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind=\'customer\'\n WHERE account.finance_party_id IS NULL OR custo' +
    'mer.id IS NOT NULL) lead JOIN crm_leads native ON native.id=lead.id JOIN crm_accounts account ON account.id=native.account_id\n JOIN crm_opportunities' +
    ' opportunity ON opportunity.lead_id=lead.id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=opportunity.customer_' +
    'id AND customer.company_id=lead.company_id AND customer.kind=\'customer\' AND account.finance_party_id=customer.id AND account.reviewed_by IS NOT NULL' +
    '\n LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) quote ON quote.id=opportunity.quote_' +
    'id AND quote.company_id=lead.company_id AND quote.branch_id=lead.branch_id AND quote.department_id IS NOT DISTINCT FROM lead.department_id AND quote.p' +
    'arty_id=customer.id AND quote.currency=opportunity.currency AND quote.kind=\'quote\'\n LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,pa' +
    'rty_id,currency,source_id FROM commerce_orders) sale ON sale.id=opportunity.sales_id AND sale.company_id=lead.company_id AND sale.branch_id=lead.branc' +
    'h_id AND sale.department_id IS NOT DISTINCT FROM lead.department_id AND sale.party_id=customer.id AND sale.currency=opportunity.currency AND sale.kind' +
    '=\'sales\' AND sale.source_id=quote.id\n LEFT JOIN (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.d' +
    'ata_json::jsonb->>\'guestId\' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservat' +
    'ion.kind=\'reservation\') reservation ON reservation.id=opportunity.reservation_id AND reservation.company_id=lead.company_id AND reservation.branch_i' +
    'd=lead.branch_id AND EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.comp' +
    'any_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id)\n WHERE (opportunity.quote_id IS NULL OR quote' +
    '.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) nat' +
    'ive ON native.id=lead.id AND native.company_id=lead.company_id\n WHERE opportunity.id=? AND lead.company_id=? AND (?::text IS NULL OR lead.branch_id=?' +
    ') AND (?::text IS NULL OR lead.department_id=?))::jsonb=?::jsonb',
  'crm.crm_guard_iam_current_authority': '\n NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=?::text AND company_id=?::text AND user_id=?::text)\n AND (?::integer IS NULL OR EXI' +
    'STS(SELECT 1 FROM assignments WHERE id=?::text AND version=?::bigint))\n AND iam_assignment_active(?::text,floor(extract(epoch FROM clock_timestamp())' +
    '*1000)::bigint)\n AND NOT EXISTS(SELECT 1 FROM iam_members m LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.co' +
    'nnection_id WHERE m.company_id=?::text AND m.user_id=?::text AND (m.status!=\'active\' OR (?::integer IS NOT NULL AND m.version!=?::bigint) OR (m.logi' +
    'n_policy=\'directory\' AND (i.enabled IS DISTINCT FROM true OR c.status IS DISTINCT FROM \'active\' OR i.observed_at<=floor(extract(epoch FROM clock_t' +
    'imestamp())*1000)::bigint-300000))))\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n AND (?::intege' +
    'r IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=?::text AND user_id=?::text),0)=?::bigint)\n AND EXISTS(SELECT 1 FROM iam_role' +
    's WHERE id=?::text AND company_id IN (\'*\',?::text) AND status=\'active\' AND (?::integer IS NULL OR published_revision=?::bigint))\n',
  'crm.crm_guard_hr_appointment': ' EXISTS(\n      SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (' +
    'SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at' +
    '", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status=\'activ' +
    'e\' AND p.merged_into_id IS NULL\n      JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", ' +
    '"status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id",' +
    ' "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status=\'active\'' +
    '\n      WHERE s.company_id=? AND s.kind=\'hr\' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000):' +
    ':bigint\n      AND iam_same_person(p.user_id,?,s.company_id))',
  'learning.learning_guard_sensitive_attachment_course_version': 'EXISTS(SELECT 1 FROM learning_courses WHERE id=? AND company_id=? AND version=?)',
  'learning.learning_guard_sensitive_attachment_assignment_version': 'EXISTS(SELECT 1 FROM learning_assignments WHERE id=? AND company_id=? AND version=?)',
  'learning.learning_guard_attachment_purchase_course_source': 'EXISTS(SELECT 1 FROM (SELECT c.*,NULL::text branch_id,NULL::text department_id,(to_jsonb(c)-\'version\'-\'updated_at\')::text image FROM learning_courses c WHERE c.id=?' +
    ' AND c.company_id=?) learning_file_source WHERE image=? AND TRUE AND iam_role_allows(?,?,\'learning.documents.manage\'))',
  'learning.learning_guard_attachment_purchase_assignment_source': 'EXISTS(SELECT 1 FROM (SELECT a.*,jsonb_build_object(\'assignment\',to_jsonb(a)-\'version\'-\'updated_at\',\'course\',to_jsonb(c)-\'version\'-\'updated_at\')::text' +
    ' image\n FROM learning_assignments a JOIN learning_courses c ON c.id=a.course_id AND c.company_id=a.company_id WHERE a.id=? AND a.company_id=?) learning_file_source' +
    ' WHERE image=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND (iam_role_allows(?,?,\'learning.documents.manage\') OR' +
    ' (iam_same_person(learning_file_source.learner_id,?,learning_file_source.company_id) AND learning_file_source.status IN (\'in_progress\',\'completed\'))))',
  'ecommerce.ecommerce_guard_listing_version': 'EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)',
  'ecommerce.ecommerce_guard_file_authority': '(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=ecommerce_file_scope.company_id\n    AND' +
    ' iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM' +
    ' clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'commerce.sales\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND' +
    ' g.scope_node_id=ecommerce_file_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=ecommerce_file_scope.department_id)) FROM (SELECT ?::text' +
    ' company_id,?::text branch_id,?::text department_id) ecommerce_file_scope)',
  'ecommerce.ecommerce_guard_file_review': '(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=ecommerce_file_review.company_id\n    AND' +
    ' iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM' +
    ' clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'records.review\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND' +
    ' g.scope_node_id=ecommerce_file_review.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=ecommerce_file_review.department_id)) OR EXISTS(SELECT 1 FROM' +
    ' assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=ecommerce_file_review.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM' +
    ' clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_role_allows(g.role,g.company_id,\'commerce.approve\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND' +
    ' g.scope_node_id=ecommerce_file_review.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=ecommerce_file_review.department_id))) FROM (SELECT ?::text' +
    ' company_id,?::text branch_id,?::text department_id) ecommerce_file_review)',
  'ecommerce.ecommerce_guard_file_module': 'EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> \'["ecommerce"]\'::jsonb)) AND' +
    ' (SELECT FALSE FROM (SELECT ?::text company_id) ecommerce_file_release)',
  'ecommerce.listing_witness_guard': '(SELECT jsonb_build_array(to_jsonb(listing)-\'version\'-\'updated_at\',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing' +
    ' JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND' +
    ' product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?)::jsonb=?::jsonb',
  'quality.quality_rd_attach_spec_cas': 'EXISTS(SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=? AND version=?)',
  'quality.quality_rd_attachment_purchase_guard_spec_release': 'EXISTS(SELECT 1 FROM (SELECT id,company_id,NULL::text branch_id,NULL::text department_id,\'advanced\' kind,(to_jsonb(s)-\'version\'-\'updated_at\')::text image FROM' +
    ' inventory_quality_specs s WHERE id=? AND company_id=?) quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL' +
    ' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id\n    AND' +
    ' iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM' +
    ' clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'quality.read\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND' +
    ' g.scope_node_id=quality_file_source.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM' +
    ' assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM' +
    ' clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_role_allows(g.role,g.company_id,\'quality.release\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=quality_file_source.branch_id' +
    ' OR g.scope_kind=\'department\' AND g.scope_node_id=quality_file_source.department_id)))',
  'quality.quality_rd_attachment_purchase_guard_hold_inspect': 'EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (\n SELECT id hold_id,id root_id,0' +
    ' depth FROM inventory_quality_holds\n UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id' +
    ' JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND' +
    ' parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM' +
    ' child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND' +
    ' parent.status=\'disposed\'\n JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND' +
    ' c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status=\'posted\'\n JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND' +
    ' e.count_id=c.id AND e.action=\'post\'\n WHERE walk.depth<64 AND child.id=parent.id||\'-remaining-\'||c.id AND child.source_id=parent.source_id||\':remaining:\'||c.id' +
    ' AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0\n ), roots AS (SELECT DISTINCT ON(hold_id)' +
    ' hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)\n SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,\n' +
    ' COALESCE(origin.kind,\'advanced\') kind,CASE WHEN origin.kind=\'customer-return\' THEN \'inventory.stock-core\' ELSE \'supply.stock\' END stock_capability,\n CASE WHEN' +
    ' origin.kind=\'customer-return\' THEN \'finance.sales-posting\' ELSE \'finance.inventory-valuation\' END finance_capability,\n' +
    ' jsonb_build_array(jsonb_build_object(\'id\',h.id,\'company\',h.company_id,\'branch\',h.branch_id,\'warehouse\',h.warehouse_id,\'product\',h.product_id,\'lot\',h.lot_id,' +
    '\'sourceType\',h.source_type,\'sourceId\',h.source_id,\'spec\',h.spec_id,\'specVersion\',h.spec_version,\'creator\',h.created_by,\'quantity\',h.held_quantity_milli),jsonb' +
    '_build_object(\'id\',root.id,\'company\',root.company_id,\'branch\',root.branch_id,\'warehouse\',root.warehouse_id,\'product\',root.product_id,\'lot\',root.lot_id,\'sourc' +
    'eType\',root.source_type,\'sourceId\',root.source_id,\'spec\',root.spec_id,\'specVersion\',root.spec_version,\'creator\',root.created_by,\'quantity\',root.held_quantity_m' +
    'illi),to_jsonb(origin)) witness\n FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id\n LEFT JOIN' +
    ' (SELECT \'receipt\'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id' +
    ' owner_id,a.quantity_milli,a.value_minor,NULL::text created_by\n FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON' +
    ' line.id=a.fulfillment_line_id\n JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>\'service\'\n JOIN commerce_fulfillments f ON' +
    ' f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind=\'purchase\'\n WHERE a.quality_hold_id IS NOT NULL AND' +
    ' a.disposition=\'quarantine\' UNION ALL SELECT \'customer-return\'::text kind,\'quality-return-\'||receipt.command_id||\'-\'||line.ordinal::text' +
    ' hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by' +
    ' created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind=\'sales\'\n JOIN commerce_fulfillments f ON' +
    ' f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id\n JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON' +
    ' fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id\n JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND' +
    ' ol.product_id=line.product_id AND ol.item_type<>\'service\'\n JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation=\'commerce.return.approve\'' +
    ' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>\'companyId\'=r.company_id\n WHERE r.kind=\'customer_return\' AND r.status IN' +
    ' (\'approved\',\'posted\') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT' +
    ' \'customer-return\'::text kind,\'quality-return-\'||receipt.command_id||\'-\'||line.ordinal::text||\'-\'||allocation.lot_ordinal::text' +
    ' hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id' +
    ' owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND' +
    ' o.company_id=r.company_id AND o.kind=\'sales\'\n JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id\n JOIN' +
    ' commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id\n JOIN' +
    ' commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>\'service\'\n JOIN command_receipts receipt' +
    ' ON receipt.record_id=r.id AND receipt.operation=\'commerce.return.approve\' AND receipt.actor_id=r.approved_by AND' +
    ' receipt.authority_json::jsonb->>\'companyId\'=r.company_id\n JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM' +
    ' commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id\n JOIN inventory_fulfillment_lot_allocations original ON' +
    ' original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id\n WHERE r.kind=\'customer_return\' AND' +
    ' r.status IN (\'approved\',\'posted\')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND' +
    ' origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND' +
    ' origin.quantity_milli=root.held_quantity_milli\n AND ((origin.kind=\'receipt\' AND root.source_type=\'goods_receipt\') OR (origin.kind=\'customer-return\' AND' +
    ' root.source_type=\'customer_return\' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?)' +
    ' quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND' +
    ' g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM' +
    ' clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_role_allows(g.role,g.company_id,\'quality.read\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=quality_file_source.branch_id OR' +
    ' g.scope_kind=\'department\' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND' +
    ' g.company_id=quality_file_source.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_role_allows(g.role,g.company_id,\'quality.inspect\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=quality_file_source.branch_id' +
    ' OR g.scope_kind=\'department\' AND g.scope_node_id=quality_file_source.department_id)))',
  'quality.quality_rd_attachment_purchase_guard_hold_release': 'EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (\n SELECT id hold_id,id root_id,0' +
    ' depth FROM inventory_quality_holds\n UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id' +
    ' JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND' +
    ' parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM' +
    ' child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND' +
    ' parent.status=\'disposed\'\n JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND' +
    ' c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status=\'posted\'\n JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND' +
    ' e.count_id=c.id AND e.action=\'post\'\n WHERE walk.depth<64 AND child.id=parent.id||\'-remaining-\'||c.id AND child.source_id=parent.source_id||\':remaining:\'||c.id' +
    ' AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0\n ), roots AS (SELECT DISTINCT ON(hold_id)' +
    ' hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)\n SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,\n' +
    ' COALESCE(origin.kind,\'advanced\') kind,CASE WHEN origin.kind=\'customer-return\' THEN \'inventory.stock-core\' ELSE \'supply.stock\' END stock_capability,\n CASE WHEN' +
    ' origin.kind=\'customer-return\' THEN \'finance.sales-posting\' ELSE \'finance.inventory-valuation\' END finance_capability,\n' +
    ' jsonb_build_array(jsonb_build_object(\'id\',h.id,\'company\',h.company_id,\'branch\',h.branch_id,\'warehouse\',h.warehouse_id,\'product\',h.product_id,\'lot\',h.lot_id,' +
    '\'sourceType\',h.source_type,\'sourceId\',h.source_id,\'spec\',h.spec_id,\'specVersion\',h.spec_version,\'creator\',h.created_by,\'quantity\',h.held_quantity_milli),jsonb' +
    '_build_object(\'id\',root.id,\'company\',root.company_id,\'branch\',root.branch_id,\'warehouse\',root.warehouse_id,\'product\',root.product_id,\'lot\',root.lot_id,\'sourc' +
    'eType\',root.source_type,\'sourceId\',root.source_id,\'spec\',root.spec_id,\'specVersion\',root.spec_version,\'creator\',root.created_by,\'quantity\',root.held_quantity_m' +
    'illi),to_jsonb(origin)) witness\n FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id\n LEFT JOIN' +
    ' (SELECT \'receipt\'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id' +
    ' owner_id,a.quantity_milli,a.value_minor,NULL::text created_by\n FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON' +
    ' line.id=a.fulfillment_line_id\n JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>\'service\'\n JOIN commerce_fulfillments f ON' +
    ' f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind=\'purchase\'\n WHERE a.quality_hold_id IS NOT NULL AND' +
    ' a.disposition=\'quarantine\' UNION ALL SELECT \'customer-return\'::text kind,\'quality-return-\'||receipt.command_id||\'-\'||line.ordinal::text' +
    ' hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by' +
    ' created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind=\'sales\'\n JOIN commerce_fulfillments f ON' +
    ' f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id\n JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON' +
    ' fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id\n JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND' +
    ' ol.product_id=line.product_id AND ol.item_type<>\'service\'\n JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation=\'commerce.return.approve\'' +
    ' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>\'companyId\'=r.company_id\n WHERE r.kind=\'customer_return\' AND r.status IN' +
    ' (\'approved\',\'posted\') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT' +
    ' \'customer-return\'::text kind,\'quality-return-\'||receipt.command_id||\'-\'||line.ordinal::text||\'-\'||allocation.lot_ordinal::text' +
    ' hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id' +
    ' owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND' +
    ' o.company_id=r.company_id AND o.kind=\'sales\'\n JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id\n JOIN' +
    ' commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id\n JOIN' +
    ' commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>\'service\'\n JOIN command_receipts receipt' +
    ' ON receipt.record_id=r.id AND receipt.operation=\'commerce.return.approve\' AND receipt.actor_id=r.approved_by AND' +
    ' receipt.authority_json::jsonb->>\'companyId\'=r.company_id\n JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM' +
    ' commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id\n JOIN inventory_fulfillment_lot_allocations original ON' +
    ' original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id\n WHERE r.kind=\'customer_return\' AND' +
    ' r.status IN (\'approved\',\'posted\')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND' +
    ' origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND' +
    ' origin.quantity_milli=root.held_quantity_milli\n AND ((origin.kind=\'receipt\' AND root.source_type=\'goods_receipt\') OR (origin.kind=\'customer-return\' AND' +
    ' root.source_type=\'customer_return\' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?)' +
    ' quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND' +
    ' g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM' +
    ' clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_role_allows(g.role,g.company_id,\'quality.read\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=quality_file_source.branch_id OR' +
    ' g.scope_kind=\'department\' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND' +
    ' g.company_id=quality_file_source.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_role_allows(g.role,g.company_id,\'quality.release\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=quality_file_source.branch_id' +
    ' OR g.scope_kind=\'department\' AND g.scope_node_id=quality_file_source.department_id)))',
  'quality.quality_rd_attachment_purchase_guard_hold_hold': 'EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (\n SELECT id hold_id,id root_id,0' +
    ' depth FROM inventory_quality_holds\n UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id' +
    ' JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND' +
    ' parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM' +
    ' child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND' +
    ' parent.status=\'disposed\'\n JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND' +
    ' c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status=\'posted\'\n JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND' +
    ' e.count_id=c.id AND e.action=\'post\'\n WHERE walk.depth<64 AND child.id=parent.id||\'-remaining-\'||c.id AND child.source_id=parent.source_id||\':remaining:\'||c.id' +
    ' AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0\n ), roots AS (SELECT DISTINCT ON(hold_id)' +
    ' hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)\n SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,\n' +
    ' COALESCE(origin.kind,\'advanced\') kind,CASE WHEN origin.kind=\'customer-return\' THEN \'inventory.stock-core\' ELSE \'supply.stock\' END stock_capability,\n CASE WHEN' +
    ' origin.kind=\'customer-return\' THEN \'finance.sales-posting\' ELSE \'finance.inventory-valuation\' END finance_capability,\n' +
    ' jsonb_build_array(jsonb_build_object(\'id\',h.id,\'company\',h.company_id,\'branch\',h.branch_id,\'warehouse\',h.warehouse_id,\'product\',h.product_id,\'lot\',h.lot_id,' +
    '\'sourceType\',h.source_type,\'sourceId\',h.source_id,\'spec\',h.spec_id,\'specVersion\',h.spec_version,\'creator\',h.created_by,\'quantity\',h.held_quantity_milli),jsonb' +
    '_build_object(\'id\',root.id,\'company\',root.company_id,\'branch\',root.branch_id,\'warehouse\',root.warehouse_id,\'product\',root.product_id,\'lot\',root.lot_id,\'sourc' +
    'eType\',root.source_type,\'sourceId\',root.source_id,\'spec\',root.spec_id,\'specVersion\',root.spec_version,\'creator\',root.created_by,\'quantity\',root.held_quantity_m' +
    'illi),to_jsonb(origin)) witness\n FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id\n LEFT JOIN' +
    ' (SELECT \'receipt\'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id' +
    ' owner_id,a.quantity_milli,a.value_minor,NULL::text created_by\n FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON' +
    ' line.id=a.fulfillment_line_id\n JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>\'service\'\n JOIN commerce_fulfillments f ON' +
    ' f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind=\'purchase\'\n WHERE a.quality_hold_id IS NOT NULL AND' +
    ' a.disposition=\'quarantine\' UNION ALL SELECT \'customer-return\'::text kind,\'quality-return-\'||receipt.command_id||\'-\'||line.ordinal::text' +
    ' hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by' +
    ' created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind=\'sales\'\n JOIN commerce_fulfillments f ON' +
    ' f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id\n JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON' +
    ' fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id\n JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND' +
    ' ol.product_id=line.product_id AND ol.item_type<>\'service\'\n JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation=\'commerce.return.approve\'' +
    ' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>\'companyId\'=r.company_id\n WHERE r.kind=\'customer_return\' AND r.status IN' +
    ' (\'approved\',\'posted\') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT' +
    ' \'customer-return\'::text kind,\'quality-return-\'||receipt.command_id||\'-\'||line.ordinal::text||\'-\'||allocation.lot_ordinal::text' +
    ' hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id' +
    ' owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND' +
    ' o.company_id=r.company_id AND o.kind=\'sales\'\n JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id\n JOIN' +
    ' commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id\n JOIN' +
    ' commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>\'service\'\n JOIN command_receipts receipt' +
    ' ON receipt.record_id=r.id AND receipt.operation=\'commerce.return.approve\' AND receipt.actor_id=r.approved_by AND' +
    ' receipt.authority_json::jsonb->>\'companyId\'=r.company_id\n JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM' +
    ' commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id\n JOIN inventory_fulfillment_lot_allocations original ON' +
    ' original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id\n WHERE r.kind=\'customer_return\' AND' +
    ' r.status IN (\'approved\',\'posted\')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND' +
    ' origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND' +
    ' origin.quantity_milli=root.held_quantity_milli\n AND ((origin.kind=\'receipt\' AND root.source_type=\'goods_receipt\') OR (origin.kind=\'customer-return\' AND' +
    ' root.source_type=\'customer_return\' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?)' +
    ' quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND' +
    ' g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM' +
    ' clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_role_allows(g.role,g.company_id,\'quality.read\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=quality_file_source.branch_id OR' +
    ' g.scope_kind=\'department\' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND' +
    ' g.company_id=quality_file_source.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND' +
    ' iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'quality.hold\')\n ' +
    '   AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind=\'department\' AND' +
    ' g.scope_node_id=quality_file_source.department_id)))',
  'platform.pl_guard_attachment_owner_version': 'EXISTS(SELECT 1 FROM company_release_acceptances WHERE id=? AND company_id=? AND version=?)',
  'platform.pl_guard_release_version': 'EXISTS(SELECT 1 FROM company_release_acceptances WHERE company_id=? AND id=? AND version=? AND revoked_at IS NULL)',
  'platform.pl_guard_release_latest': 'EXISTS(SELECT 1 FROM company_release_acceptances WHERE company_id=? AND id=? AND id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=? AND latest.scope_version=? ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1))',
  'platform.pl_guard_release_configuration': 'EXISTS(SELECT 1 FROM company_release_revisions WHERE company_id=? AND revision=?)',
  'platform.pl_guard_legal_release_configuration': 'EXISTS(SELECT 1 FROM company_legal_release_revisions WHERE company_id=? AND revision=?)',
  'platform.pl_guard_release_setup': 'EXISTS(SELECT 1 FROM (SELECT "company_id","status","version" FROM company_business_acceptance) company_business_acceptance WHERE company_id=? AND status=\'accepted\' AND version=?)',
  'platform.pl_guard_release_establishment': '(SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=? AND kind=\'branch\' AND status=\'active\')=1',
  'platform.pl_guard_release_currency': '(SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>\'THB\')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>\'THB\')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>\'THB\')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>\'currency\' IS DISTINCT FROM \'THB\')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status=\'active\' AND (c.country_code<>\'TH\' OR c.currency<>\'THB\'))\n    FROM (SELECT ?::text AS id) scope_company)',
  'platform.pl_guard_pms_feature_release': 'EXISTS(SELECT 1 FROM company_release_acceptances r JOIN company_release_revisions c ON c.company_id=r.company_id\n          WHERE r.id=? AND r.company_id=? AND r.version=? AND r.revoked_at IS NULL AND r.configuration_revision=c.revision\n          AND r.scope_version=? AND r.software_version=?)',
  'platform.pl_guard_pms_legal_feature_release': 'EXISTS(SELECT 1 FROM company_release_acceptances r JOIN company_legal_release_revisions c ON c.company_id=r.company_id\n          WHERE r.id=? AND r.company_id=? AND r.version=? AND r.revoked_at IS NULL AND r.configuration_revision=c.revision\n          AND r.scope_version=? AND r.software_version=?)',
  'platform.release_independent': 'NOT iam_same_person(?,?,?)',
  'platform.pms_feature_reviewers': 'EXISTS(SELECT 1 FROM company_release_acceptances release\n    JOIN company_release_revisions revision ON revision.company_id=release.company_id\n    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id\n    WHERE release.company_id=? AND release.revoked_at IS NULL\n    AND release.scope_version=\'thai-hotel-v1-crm-analytics\' AND release.software_version=?\n    AND release.configuration_revision=revision.revision AND setup.status=\'accepted\' AND setup.version=release.setup_version\n    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)\n    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind=\'branch\' AND branch.status=\'active\')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>\'THB\')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>\'THB\')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>\'THB\')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>\'currency\' IS DISTINCT FROM \'THB\')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status=\'active\' AND (c.country_code<>\'TH\' OR c.currency<>\'THB\'))\n    FROM (SELECT release.company_id::text AS id) scope_company)\n    AND NOT EXISTS(SELECT 1 FROM (VALUES (\'documentation\',\'organization.manage\'),(\'hotel\',\'pms.approve\'),(\'crm_analytics\',\'commerce.approve\'),(\'marketing_analytics\',\'records.write\'),(\'restaurant\',\'pos.approve\'),(\'procurement\',\'organization.manage\'),(\'hr\',\'people.manage\'),(\'thai_payroll\',\'payroll.approve\'),(\'ai\',\'organization.manage\'),(\'money_access\',\'finance.approve\'),(\'release\',\'organization.manage\'),(\'operations\',\'organization.manage\'),(\'hotel_signoff\',\'pms.approve\'),(\'payroll_signoff\',\'payroll.approve\'),(\'finance_signoff\',\'finance.approve\')) AS required(id,permission) WHERE NOT EXISTS(\n      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id\n      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id\n      AND gate.state=\'passed\' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id\n      AND reviewer.company_id=release.company_id AND reviewer.scope_kind=\'holding\'\n      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)\n      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))))',
  'platform.pms_feature_reviewers.unbuilt': 'FALSE',
  'platform.pms_legal_feature_reviewers': 'EXISTS(SELECT 1 FROM company_release_acceptances release\n    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id\n    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id\n    WHERE release.company_id=? AND release.revoked_at IS NULL\n    AND release.scope_version=\'legal-th-operations-v1\' AND release.software_version=?\n    AND release.configuration_revision=revision.revision AND setup.status=\'accepted\' AND setup.version=release.setup_version\n    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)\n    \n    AND NOT EXISTS(SELECT 1 FROM (VALUES (\'legal_workflows\',\'legal.manage\'),(\'legal_content\',\'legal.manage\'),(\'legal_access\',\'organization.manage\'),(\'legal_documents\',\'legal.manage\'),(\'legal_ai\',\'legal.manage\'),(\'legal_release\',\'organization.manage\'),(\'legal_operations\',\'organization.manage\')) AS required(id,permission) WHERE NOT EXISTS(\n      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id\n      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id\n      AND gate.state=\'passed\' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id\n      AND reviewer.company_id=release.company_id AND reviewer.scope_kind=\'holding\'\n      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)\n      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))))',
  'platform.pms_legal_feature_reviewers.unbuilt': 'FALSE',
  'identity.workflow_assignment_guard': 'EXISTS(SELECT 1 FROM assignments WHERE id=? AND user_id=? AND role=? AND company_id=? AND (scope_kind=\'holding\' OR (scope_kind=\'branch\' AND scope_node_id=?::text) OR (scope_kind=\'department\' AND scope_node_id=?::text)) AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint))',
  'identity.staff_company_authority_guard': 'EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND iam_role_allows(role,company_id,?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND scope_kind=\'holding\' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)',
  'identity.staff_person_assignment_guard': '(SELECT COUNT(*) FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id\n    WHERE iam_same_person(p.user_id,?,p.company_id) AND p.company_id=? AND p.status=\'active\' AND p.merged_into_id IS NULL AND e.status=\'active\'\n    AND e.start_date<=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE \'UTC\',\'YYYY-MM-DD\')))=1\n    AND EXISTS(SELECT 1 FROM assignments WHERE iam_same_person(user_id,?,company_id) AND company_id=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)',
  'identity.staff_task_configure_guard': 'EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "branch_id", "department_id", "title", "description", "creator_user_id", "assignee_user_id", "due_at", "project_id", "completion_note", "start_approvers_json", "completion_approvers_json", "state", "blocked_reason", "revision", "version", "template_id", "template_version", "schedule_id", "occurrence_at", "created_at", "updated_at" FROM staff_tasks) t LEFT JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id WHERE t.id=? AND t.company_id=? AND (iam_same_person(t.creator_user_id,?,t.company_id) OR iam_same_person(p.owner_user_id,?,t.company_id)))',
  'identity.collaboration_home_person_guard': 'EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (CASE WHEN ?::text IS NOT NULL THEN a.scope_kind=\'department\' AND a.scope_node_id=? WHEN ?::text IS NOT NULL THEN a.scope_kind=\'holding\' OR (a.scope_kind=\'branch\' AND a.scope_node_id=?) OR (a.scope_kind=\'department\' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=?)) ELSE TRUE END))',
  'identity.payroll_mapping_review_guard': 'EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "pay_group_id", "chart_id", "accounts_json", "status", "version", "created_by", "approved_by", "created_at", "updated_at" FROM hr_payroll_account_mappings) hr_payroll_account_mappings WHERE id=? AND company_id=? AND status=\'draft\' AND version=? AND NOT iam_same_person(created_by,?,company_id))',
  'identity.payroll_run_review_guard': 'EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "pay_group_id", "country_pack_id", "period_start", "period_end", "pay_date", "currency", "mode", "status", "revision", "totals_json", "input_digest", "error_message", "version", "created_by", "approved_by", "posted_by", "created_at", "updated_at", "scope_engagement_id", "submitted_by", "submitted_digest", "submitted_at", "adjustment_of_run_id" FROM hr_payroll_runs) hr_payroll_runs WHERE id=? AND company_id=? AND version=? AND status=\'in_review\' AND submitted_by IS NOT NULL AND NOT iam_same_person(submitted_by,?,company_id) AND submitted_digest=input_digest AND input_digest IS NOT NULL)',
  'identity.payroll_batch_review_guard': 'EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "source_type", "source_id", "currency", "status", "format_code", "file_key", "file_checksum", "total_minor", "version", "created_by", "approved_by", "exported_at", "created_at", "updated_at", "bank_account_id", "retry_requested_by" FROM hr_payment_batches) hr_payment_batches WHERE id=? AND company_id=? AND version=? AND status=\'draft\' AND NOT iam_same_person(COALESCE(retry_requested_by,created_by),?,company_id))',
  'projects.guard_member_scope': 'EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=? AND p.company_id=? AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)))',
  'organization.acceptance_submit_version_check': 'EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status IN (\'draft\',\'rejected\',\'revoked\'))',
  'organization.acceptance_review_version_check': 'EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status=\'submitted\')',
  'organization.acceptance_revoke_version_check': 'EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status=\'accepted\')',
  'organization.attachment_holding_brand_guard': '?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND kind=\'company\' AND status=\'active\')',
  'organization.attachment_branch_brand_guard': '?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind=\'branch\' AND status=\'active\')',
  'organization.attachment_company_storefront_brand_guard': '?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND id=? AND kind=\'company\' AND status=\'active\')',
  'organization.attachment_node_version_guard': 'EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND hierarchy_revision=?)',
  'organization.attachment_change_version_guard': 'EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=?)',
  'organization.dept_auth_guard_owner_power': 'EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignments WHERE id=? AND user_id=? AND company_id=? AND role=\'holding_owner\' AND scope_kind=\'holding\' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint))',
  'organization.dept_auth_guard_appointment_version': '(?=0 AND NOT EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=? AND scope_id=?)) OR EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=? AND scope_id=? AND version=?)',
  'organization.dept_auth_guard_flow_version': '(SELECT COALESCE(MAX(version),0) FROM department_flow_versions WHERE company_id=? AND department_id=?)=?',
  'organization.org_guard_appointed_hr_seat': 'EXISTS(SELECT 1 FROM authority_seats seat JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) person ON person.id=seat.person_id AND person.company_id=seat.company_id WHERE seat.company_id=? AND seat.kind=\'hr\' AND seat.scope_id=seat.company_id AND seat.person_id=? AND iam_same_person(person.user_id,?,person.company_id) AND person.status=\'active\' AND seat.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)',
  'organization.org_guard_appointed_policy_person': 'EXISTS(SELECT 1 FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.id=? AND p.company_id=? AND iam_same_person(p.user_id,?,p.company_id) AND p.status=\'active\' AND e.status=\'active\' AND (?::text IS NULL OR e.position_id=?))',
  'organization.org_guard_appointed_policy_authority': 'EXISTS(SELECT 1 FROM authority_seats s JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id WHERE s.company_id=? AND s.kind=\'hr\' AND s.scope_id=s.company_id AND s.person_id=? AND iam_same_person(p.user_id,?,p.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)',
  'organization.org_guard_change_version_submitted': 'EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND state=\'submitted\')',
  'organization.org_guard_independent_review': 'NOT iam_same_person(?,?,?)',
  'organization.org_guard_node_version': 'EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND hierarchy_revision=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?)',
  'organization.org_guard_branch_active': 'EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind=\'branch\' AND status=\'active\')',
  'organization.planning_resource_branch_guard': 'EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind IN (\'branch\',\'headquarters\') AND status=\'active\')',
  'organization.org_guard_node_no_children': 'NOT EXISTS(SELECT 1 FROM organization_nodes WHERE company_id=? AND parent_id=? AND status<>\'archived\')',
  'organization.org_guard_node_slug_available': 'NOT EXISTS(SELECT 1 FROM organization_nodes destination JOIN organization_nodes source ON source.id=? AND source.company_id=destination.company_id WHERE destination.company_id=? AND destination.parent_id=? AND destination.slug=source.slug)',
  'organization.org_guard_relocation_head': 'EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=\'head\' AND scope_id=? AND version=? AND position_id IS NOT DISTINCT FROM ? AND person_id IS NOT DISTINCT FROM ? AND effective_at IS NOT DISTINCT FROM ?)',
  'organization.org_guard_relocation_head_absent': 'NOT EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=\'head\' AND scope_id=?)',
  'organization.org_guard_relocation_legacy_head': 'EXISTS(SELECT 1 FROM department_heads WHERE company_id=? AND department_id=? AND version=? AND person_id=?)',
  'organization.org_guard_relocation_legacy_head_absent': 'NOT EXISTS(SELECT 1 FROM department_heads WHERE company_id=? AND department_id=?)',
  'organization.org_guard_relocation_flow': '(SELECT id FROM department_flow_versions WHERE company_id=? AND department_id=? ORDER BY version DESC LIMIT 1)=? AND EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND department_id=? AND version=? AND steps_json=?::jsonb)',
  'organization.org_guard_relocation_flow_absent': 'NOT EXISTS(SELECT 1 FROM department_flow_versions WHERE company_id=? AND department_id=?)',
  'organization.org_guard_change_version_editable': 'EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND state IN (\'draft\',\'rejected\'))',
  'organization.org_guard_conversation_rollout_open': 'EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND (TRUE AND TRUE))',
  'organization.org_guard_conversation_rollout_prod': 'EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=worker_company.id AND f.module_id=\'collaboration\' AND (CASE WHEN f.module_id=\'legal\' THEN f.rollout_state IN (\'pilot\',\'available\') AND FALSE ELSE (f.rollout_state=\'pilot\' OR (f.rollout_state=\'available\' AND FALSE)) END)) AND FALSE))',
  'organization.org_guard_node_active_scope': 'EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind=? AND status=\'active\')',
  'organization.org_guard_organization_graph': '((SELECT jsonb_build_object(\n \'people\',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=?),\n \'engagements\',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=?),\n \'positions\',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),\n \'levels\',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),\n \'nodes\',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?)\n)::text snapshot)::jsonb = ?::jsonb)',
  'organization.people_directory_guard_department': '?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND kind=\'department\' AND status=\'active\')',
  'organization.people_hire_placement_guard': 'EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND status=\'active\') AND (?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND status=\'active\'))',
  'organization.spending_template_guard': 'COALESCE((SELECT version FROM spending_approval_templates WHERE company_id=?),1)=?',
  'organization.staff_settings_guard_level_version': 'EXISTS(SELECT 1 FROM staff_levels WHERE id=? AND company_id=? AND version=?)',
  'organization.staff_settings_guard_level_active': 'EXISTS(SELECT 1 FROM staff_levels WHERE id=? AND company_id=? AND active=1)',
  'organization.staff_settings_guard_department': 'EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind=\'department\' AND status=\'active\')',
  'organization.staff_settings_guard_head_version': '(?=0 AND NOT EXISTS(SELECT 1 FROM department_heads WHERE department_id=?)) OR EXISTS(SELECT 1 FROM department_heads WHERE department_id=? AND version=?)',
  'planning.active_resource_version': 'EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND status=\'active\' AND version=? AND (?::text IS NULL OR branch_id=?))',
  'planning.calendar_version': 'COALESCE((SELECT version FROM production_resource_calendar WHERE resource_id=? AND work_date=?),0)=?',
  'planning.released_capacity': 'COALESCE((SELECT sum(minutes) FROM planning_resource_allocations WHERE resource_id=? AND work_date=? AND released_at IS NULL),0)<=?',
  'agent.ag_guard_private_session': 'EXISTS(SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status=\'active\' AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)',
  'commerce.commerce_rd_guard_attachment_file_scope_inventory_prepare': '(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch ' +
    'FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'inventory.prepare\')\n' +
    '    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=commerce_file_scope.department_id))) ' +
    'FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)',
  'commerce.commerce_rd_guard_attachment_file_scope_inventory_prepare_purchase': '(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch ' +
    'FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'inventory.prepare\')\n' +
    '    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=commerce_file_scope.department_id)) ' +
    'OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch ' +
    'FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'commerce.purchase\')\n' +
    '    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=commerce_file_scope.department_id))) ' +
    'FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)',
  'commerce.commerce_rd_guard_attachment_file_scope_purchase': '(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch ' +
    'FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'commerce.purchase\')\n' +
    '    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=commerce_file_scope.department_id))) ' +
    'FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)',
  'commerce.commerce_rd_guard_attachment_file_scope_sales': '(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch ' +
    'FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'commerce.sales\')\n' +
    '    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=commerce_file_scope.department_id))) ' +
    'FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)',
  'commerce.commerce_rd_guard_attachment_order_version': 'EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=?)',
  'commerce.commerce_rd_guard_attachment_product_version': 'EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND version=?)',
  'commerce.commerce_rd_guard_attachment_purchase_order_version': 'EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND kind=\'purchase\')',
  'commerce.commerce_rd_guard_attachment_return_version': 'EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND version=?)',
  'commerce.commerce_rd_guard_fulfillment_order_version': 'EXISTS(SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=? AND f.version=?)',
  'commerce.commerce_rd_guard_attachment_source_fulfillment': '(SELECT to_jsonb(commerce_file_target)-\'version\'-\'updated_at\' FROM commerce_fulfillments commerce_file_target WHERE commerce_file_target.id=?)=?::jsonb AND EXISTS(SELECT ' +
    '1 FROM commerce_orders WHERE id=? AND company_id=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?::text AND department_id IS NOT DISTINCT FROM ?::text)',
  'commerce.commerce_rd_guard_attachment_source_order': '(SELECT to_jsonb(commerce_file_target)-\'version\'-\'updated_at\' FROM commerce_orders commerce_file_target WHERE commerce_file_target.id=?)=?::jsonb AND EXISTS(SELECT 1 FROM ' +
    'commerce_orders WHERE id=? AND company_id=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?::text AND department_id IS NOT DISTINCT FROM ?::text)',
  'commerce.commerce_rd_guard_attachment_source_return': '(SELECT to_jsonb(commerce_file_target)-\'version\'-\'updated_at\' FROM commerce_returns commerce_file_target WHERE commerce_file_target.id=?)=?::jsonb AND EXISTS(SELECT 1 FROM ' +
    'commerce_orders WHERE id=? AND company_id=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?::text AND department_id IS NOT DISTINCT FROM ?::text)',
  'commerce.commerce_rd_transit_active_location': 'EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND status=\'active\')',
  'commerce.commerce_rd_transit_product_version': 'EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status=\'active\' AND version=?)',
  'commerce.commerce_rd_guard_fulfillment_invoice_absent': 'EXISTS(SELECT 1 FROM commerce_fulfillments WHERE id=? AND version=? AND invoice_id IS NULL)',
  'commerce.commerce_rd_guard_invoice_goods_carrying': 'EXISTS(SELECT 1 FROM commerce_fulfillments f\n      JOIN commerce_fulfillment_lines l ON l.fulfillment_id=f.id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" ' +
    'FROM finance_journals) j ON j.id=f.journal_id\n      WHERE f.id=? AND f.invoice_id=? AND f.version=? AND j.id=? AND j.version=? AND j.status=\'posted\'\n      AND l.id=? AND ' +
    'l.quantity_milli=? AND l.value_minor=? AND l.subtotal_minor=? AND l.tax_minor=?\n      AND l.stock_currency IS NOT DISTINCT FROM ?::text)',
  'commerce.commerce_rd_guard_mfg_functional_currency': 'EXISTS(SELECT 1 FROM commerce_settings s JOIN finance_charts c ON c.id=s.chart_id WHERE s.company_id=? AND s.chart_id=? AND c.base_currency=\'THB\' AND s.inventory_account_id=?)',
  'commerce.commerce_rd_guard_mfg_inventory_mapping': 'EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=? AND chart_id=? AND inventory_account_id=?)',
  'commerce.commerce_rd_guard_order_confirmed_version': 'EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND state IN (\'confirmed\',\'partially_fulfilled\'))',
  'commerce.commerce_rd_guard_order_line_fulfillable': 'EXISTS(SELECT 1 FROM commerce_order_lines WHERE id=? AND fulfilled_milli=? AND quantity_milli-fulfilled_milli>=?)',
  'commerce.commerce_rd_guard_order_state': 'EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND version=? AND state IN (?))',
  'commerce.commerce_rd_guard_order_states': 'EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND version=? AND state IN (?,?))',
  'commerce.commerce_rd_guard_posting_absent': 'NOT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=?)',
  'commerce.commerce_rd_guard_product_active_version': 'EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND version=? AND status=\'active\')',
  'commerce.commerce_rd_guard_product_company_active': 'EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status=\'active\')',
  'commerce.commerce_rd_guard_product_company_version': 'EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND version=?)',
  'commerce.commerce_rd_guard_record_source_order': 'EXISTS(SELECT 1 FROM commerce_orders s WHERE s.id=? AND s.company_id=? AND s.version=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND ' +
    'EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n' +
    '    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'commerce.read\')\n' +
    '    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=s.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=s.department_id)))',
  'commerce.commerce_rd_guard_refund_cash_account': 'EXISTS(SELECT 1 FROM (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" ' +
    'FROM finance_accounts) finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND category=\'asset\' AND status=\'active\' AND id<>? AND (id=(SELECT cash_account_id FROM ' +
    'commerce_settings WHERE company_id=finance_accounts.company_id) OR (?::text IS NOT NULL AND control_kind=\'bank\')))',
  'commerce.commerce_rd_guard_refund_foreign_credit': 'EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","department_id","return_id","invoice_id","party_id","direction","currency","chart_id","balance_account_id","amount_minor","outstanding_minor","status","beneficiary_name","beneficiary_account","approval_reason","created_by","approved_by","approved_at","version","created_at","updated_at","base_amount_minor","base_outstanding_minor","source_credit_journal_id","billing_correction_id" ' +
    'FROM finance_refund_obligations) o JOIN commerce_returns r ON r.id=o.return_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" ' +
    'FROM finance_journals) j ON j.id=o.source_credit_journal_id AND j.id=r.credit_journal_id AND j.company_id=o.company_id AND j.chart_id=o.chart_id WHERE o.id=? AND o.base_outstanding_minor=? ' +
    'AND j.status IN (\'posted\',\'reversed\'))',
  'commerce.commerce_rd_guard_return_credit_capacity': 'COALESCE((SELECT SUM(r.total_minor) FROM commerce_returns r WHERE r.invoice_id=? AND r.id<>? AND r.status IN (\'approved\',\'posted\')),0)=?',
  'commerce.commerce_rd_guard_return_invoice_unrejected': 'NOT EXISTS(SELECT 1 FROM commerce_returns WHERE invoice_id=? AND status!=\'rejected\')',
  'commerce.commerce_rd_guard_return_line_remaining': '(SELECT quantity_milli-COALESCE((SELECT SUM(rl.quantity_milli) FROM commerce_return_lines rl JOIN commerce_returns r ON r.id=rl.return_id WHERE rl.fulfillment_line_id=? AND ' +
    'r.status!=\'rejected\'),0)>=? FROM commerce_fulfillment_lines WHERE id=? AND fulfillment_id=?)',
  'commerce.commerce_rd_guard_return_pending_approved': 'NOT EXISTS(SELECT 1 FROM commerce_returns WHERE company_id=? AND status=\'approved\' AND return_date<=?)',
  'commerce.commerce_rd_guard_return_requested_version': 'EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND status=\'requested\' AND version=?)',
  'commerce.commerce_rd_guard_return_version': 'EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND version=?)',
  'commerce.commerce_rd_guard_sales_source_order': 'EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND source_id=? AND kind=\'sales\')',
  'commerce.commerce_rd_guard_service_refund_cash_source': '(SELECT image FROM (SELECT refund.id obligation_id,refund.company_id,account.id account_id,account.code,account.name,\n jsonb_agg(jsonb_build_array(receipt.image,to_jsonb(account),to_jsonb(chart),to_jsonb(returned),to_jsonb(sale),to_jsonb(fulfilled),to_jsonb(primary_completion),to_jsonb(invoiced),\n' +
    ' jsonb_build_array(refund.id,refund.company_id,refund.return_id,refund.invoice_id,refund.party_id,refund.direction,refund.currency,refund.chart_id,refund.balance_account_id,refund.amount_minor,refund.base_amount_minor,refund.source_credit_journal_id),\n' +
    ' (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" ' +
    'FROM finance_journal_lines) line WHERE line.journal_id=receipt.journal_id)) ORDER BY receipt.id)::text image\n FROM (SELECT "id","company_id","branch_id","department_id","return_id","invoice_id","party_id","direction","currency","chart_id","balance_account_id","amount_minor","outstanding_minor","status","beneficiary_name","beneficiary_account","approval_reason","created_by","approved_by","approved_at","version","created_at","updated_at","base_amount_minor","base_outstanding_minor","source_credit_journal_id","billing_correction_id" ' +
    'FROM finance_refund_obligations) refund\n JOIN commerce_returns returned ON returned.id=refund.return_id AND returned.company_id=refund.company_id AND returned.invoice_id=refund.invoice_id ' +
    'AND returned.credit_journal_id=refund.source_credit_journal_id\n JOIN commerce_orders sale ON sale.id=returned.order_id AND sale.company_id=refund.company_id AND sale.kind=\'sales\' ' +
    'AND sale.party_id=refund.party_id AND sale.currency=refund.currency\n JOIN commerce_fulfillments fulfilled ON fulfilled.id=returned.fulfillment_id AND fulfilled.order_id=sale.id ' +
    'AND fulfilled.invoice_id=refund.invoice_id\n JOIN (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" ' +
    'FROM finance_invoices) invoice ON invoice.id=refund.invoice_id AND invoice.company_id=refund.company_id AND invoice.party_id=refund.party_id AND invoice.kind=\'receivable\' ' +
    'AND invoice.currency=refund.currency AND invoice.debit_account_id=refund.balance_account_id AND invoice.source_type=\'commerce_fulfillment\'\n JOIN commerce_fulfillments primary_completion ' +
    'ON primary_completion.id=invoice.source_id AND primary_completion.order_id=sale.id AND primary_completion.invoice_id=invoice.id AND primary_completion.completion_kind=\'service\' ' +
    'AND primary_completion.journal_id IS NULL\n JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" ' +
    'FROM finance_journals) invoiced ON invoiced.id=invoice.journal_id AND invoiced.company_id=refund.company_id AND invoiced.chart_id=refund.chart_id AND invoiced.currency=refund.currency ' +
    'AND invoiced.status=\'posted\' AND invoiced.source_type=\'invoice\' AND invoiced.source_id=invoice.id\n JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" ' +
    'FROM finance_parties) customer ON customer.id=refund.party_id AND customer.company_id=refund.company_id AND customer.kind=\'customer\' AND customer.person_id IS NULL\n JOIN ' +
    '(SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" ' +
    'FROM finance_journals) credit ON credit.id=refund.source_credit_journal_id AND credit.company_id=refund.company_id AND credit.chart_id=refund.chart_id AND credit.currency=refund.currency ' +
    'AND credit.status=\'posted\' AND credit.source_type=\'credit_note\' AND credit.source_id=returned.id\n JOIN (SELECT p.id,p.company_id,p.party_id,p.currency,p.amount_minor,p.bank_account,p.journal_id,p.created_by,p.status,invoice.id ' +
    'invoice_id,\n jsonb_build_array(to_jsonb(receipt),to_jsonb(created),to_jsonb(allocation),\n jsonb_build_array(p.id,p.company_id,p.party_id,p.kind,p.currency,p.amount_minor,p.bank_account,p.journal_id,p.created_by,p.created_at),\n' +
    ' jsonb_build_array(invoice.id,invoice.company_id,invoice.party_id,invoice.kind,invoice.currency,invoice.total_minor,invoice.source_type,invoice.source_id))::text image\n FROM ' +
    'finance_payments p JOIN finance_customer_receipts receipt ON receipt.payment_id=p.id AND receipt.company_id=p.company_id AND receipt.currency=p.currency AND receipt.amount_minor=p.amount_minor ' +
    'AND receipt.issued_by=p.created_by\n JOIN finance_allocations allocation ON allocation.payment_id=p.id AND allocation.company_id=p.company_id AND allocation.amount_minor=p.amount_minor\n' +
    ' JOIN finance_invoices invoice ON invoice.id=allocation.invoice_id AND invoice.company_id=p.company_id AND invoice.party_id=p.party_id AND invoice.currency=p.currency AND ' +
    'invoice.kind=\'receivable\'\n JOIN command_receipts created ON created.record_id=invoice.id AND created.operation=\'commerce.invoice.settle\' AND created.actor_id=p.created_by ' +
    'AND created.authority_json::jsonb->>\'companyId\'=p.company_id AND created.result_json::jsonb->>\'paymentId\'=p.id\n JOIN finance_journals journal ON journal.id=p.journal_id AND ' +
    'journal.company_id=p.company_id AND journal.source_type=\'commerce_payment\' AND journal.source_id=p.id AND journal.currency=p.currency AND journal.status IN (\'posted\',\'reversed\')\n' +
    ' JOIN finance_financial_events captured ON captured.journal_id=journal.id AND captured.company_id=p.company_id AND captured.source_type=\'commerce_payment\' AND captured.source_id=p.id ' +
    'AND captured.legacy_snapshot=0\n JOIN money_transaction_snapshots money ON money.company_id=p.company_id AND money.source_type=\'finance_payment\' AND money.source_id=p.id AND ' +
    'money.amount_kind=\'settled\' AND money.currency=p.currency AND money.currency_scale=2 AND money.amount_units=p.amount_minor\n WHERE p.kind=\'receipt\' AND p.amount_minor>0 AND ' +
    '((p.status=\'settled\' AND journal.status=\'posted\') OR (p.status=\'voided\' AND journal.status=\'reversed\'))\n AND receipt.snapshot_json::jsonb->>\'paymentId\'=p.id AND receipt.snapshot_json::jsonb->>\'journalId\'=p.journal_id\n' +
    ' AND jsonb_array_length(receipt.snapshot_json::jsonb->\'allocations\')=1\n AND receipt.snapshot_json::jsonb->\'allocations\' @> jsonb_build_array(jsonb_build_object(\'invoiceId\',invoice.id,\'amountMinor\',allocation.amount_minor::text))\n' +
    ' AND captured.evidence_json::jsonb->\'lines\'=(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM finance_journal_lines line WHERE line.journal_id=journal.id)\n AND ' +
    'NOT EXISTS(SELECT 1 FROM finance_allocations other WHERE other.payment_id=p.id AND other.id<>allocation.id)) receipt ON receipt.company_id=refund.company_id AND receipt.invoice_id=invoice.id ' +
    'AND receipt.party_id=refund.party_id AND receipt.currency=refund.currency AND receipt.status=\'settled\'\n JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" ' +
    'FROM finance_journals) received ON received.id=receipt.journal_id AND received.company_id=refund.company_id AND received.chart_id=refund.chart_id AND received.currency=refund.currency ' +
    'AND received.status=\'posted\'\n JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" ' +
    'FROM finance_accounts) account ON account.id=receipt.bank_account AND account.company_id=refund.company_id AND account.chart_id=refund.chart_id AND account.currency=refund.currency ' +
    'AND account.category=\'asset\' AND account.control_kind=\'bank\' AND account.status=\'active\' AND account.id<>refund.balance_account_id\n JOIN (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" ' +
    'FROM finance_charts) chart ON chart.id=refund.chart_id AND chart.company_id=refund.company_id AND chart.status=\'active\'\n WHERE refund.billing_correction_id IS NULL AND refund.direction=\'outgoing\' ' +
    'AND refund.branch_id IS NULL AND refund.department_id IS NULL\n AND returned.kind=\'customer_return\' AND returned.status=\'posted\' AND returned.branch_id IS NULL AND returned.stock_journal_id ' +
    'IS NULL AND returned.goods_fx_journal_id IS NULL AND returned.refund_minor=refund.amount_minor AND returned.base_refund_minor=refund.base_amount_minor\n AND sale.branch_id ' +
    'IS NULL AND sale.department_id IS NULL AND sale.warehouse_id IS NULL AND fulfilled.completion_kind=\'service\' AND fulfilled.journal_id IS NULL\n AND NOT EXISTS(SELECT 1 FROM ' +
    'commerce_settings configured WHERE configured.company_id=refund.company_id)\n AND EXISTS(SELECT 1 FROM commerce_fulfillment_lines actual JOIN commerce_order_lines line ON ' +
    'line.id=actual.order_line_id AND line.order_id=sale.id WHERE actual.fulfillment_id=fulfilled.id AND line.item_type=\'service\')\n AND NOT EXISTS(SELECT 1 FROM commerce_fulfillment_lines ' +
    'actual LEFT JOIN commerce_order_lines line ON line.id=actual.order_line_id AND line.order_id=sale.id WHERE actual.fulfillment_id=fulfilled.id AND line.item_type IS DISTINCT ' +
    'FROM \'service\')\n AND (SELECT count(*) FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" ' +
    'FROM finance_journal_lines) line WHERE line.journal_id=received.id)=2\n AND EXISTS(SELECT 1 FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" ' +
    'FROM finance_journal_lines) line WHERE line.journal_id=received.id AND line.account_id=account.id AND line.debit_minor=receipt.amount_minor AND line.credit_minor=0)\n AND ' +
    'EXISTS(SELECT 1 FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM ' +
    'finance_journal_lines) line WHERE line.journal_id=received.id AND line.account_id=refund.balance_account_id AND line.credit_minor=receipt.amount_minor AND line.debit_minor=0)\n' +
    ' GROUP BY refund.id,refund.company_id,account.id,account.code,account.name) original WHERE original.company_id=? AND original.obligation_id=? AND original.account_id=?)=?',
  'commerce.commerce_rd_guard_stock_absent': 'NOT EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?)',
  'commerce.commerce_rd_guard_stock_available': 'EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s WHERE s.warehouse_id=? AND s.product_id=? AND s.quantity_milli-\n' +
    '    COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0)\n    -inventory_quarantined_quantity(s.warehouse_id,s.product_id)+?>=?)',
  'commerce.commerce_rd_guard_stock_issue': 'EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? ' +
    'AND version=? AND quantity_milli>=? AND value_minor>=?)',
  'commerce.commerce_rd_guard_stock_reserve_availability': 'COALESCE((SELECT quantity_milli FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? ' +
    'AND product_id=?),0)-COALESCE((SELECT sum(quantity_milli) FROM inventory_active_reservations WHERE warehouse_id=? AND product_id=?),0)>=?',
  'commerce.commerce_rd_guard_stock_snapshot': 'EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? ' +
    'AND version=? AND quantity_milli=? AND value_minor=?)',
  'commerce.commerce_rd_guard_stock_version': 'EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? ' +
    'AND version=?)',
  'commerce.commerce_rd_guard_stock_warehouse_empty': 'NOT EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND quantity_milli>0)',
  'commerce.commerce_rd_guard_transfer_stock_snapshot': 'EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? ' +
    'AND quantity_milli=? AND value_minor=? AND version=?)',
  'commerce.commerce_rd_guard_warehouse_branch_version_active': 'EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND version=? AND status=\'active\')',
  'commerce.commerce_rd_guard_warehouse_company_active': 'EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND status=\'active\')',
  'commerce.commerce_rd_guard_warehouse_company_branch_version': 'EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND version=?)',
  'commerce.commerce_rd_guard_warehouse_product_active': 'EXISTS(SELECT 1 FROM commerce_warehouses w JOIN commerce_products p ON p.company_id=w.company_id WHERE w.id=? AND p.id=? AND w.company_id=? AND w.status=\'active\' AND p.status=\'active\')',
  'commerce.commerce_rd_guard_warehouse_version_active': 'EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND version=? AND status=\'active\')',
  'marketing.marketing_guard_attachment_asset_version': 'EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND version=?)',
  'marketing.marketing_guard_attachment_campaign_version': 'EXISTS(SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=? AND version=?)',
  'marketing.marketing_guard_form_content_exists': 'EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind=\'content\' AND status=\'active\' AND version=?)',
  'marketing.marketing_guard_module_member_exists': 'EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array(\'marketing\'::text)))',
  'marketing.marketing_guard_attachment_reviewer': '(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'records.review\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=marketing_file_review.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'commerce.approve\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=marketing_file_review.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_review)',
  'marketing.marketing_guard_file_authority': '(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'records.write\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=marketing_file_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=marketing_file_scope.department_id)) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_scope)',
  'marketing.attachment_source_asset_witness_guard': '(SELECT (to_jsonb(source)-\'version\'-\'updated_at\')::text witness FROM marketing_assets source WHERE source.id=? AND source.company_id=?)::jsonb=?::jsonb',
  'marketing.attachment_source_campaign_witness_guard': '(SELECT (to_jsonb(source)-\'version\'-\'updated_at\')::text witness FROM marketing_campaigns source WHERE source.id=? AND source.company_id=?)::jsonb=?::jsonb',
};
function assertionIdentifier(condition: string): string {
  if (Object.prototype.hasOwnProperty.call(ASSERTION_CONDITIONS, condition)) return condition;
  const identifier = Object.keys(ASSERTION_CONDITIONS).find(key => ASSERTION_CONDITIONS[key] === condition);
  if (!identifier) throw new ApiError(422, 'WORKFLOW_COMMAND_ASSERTION_UNKNOWN', 'Review the Workflow owner guard request.');
  return identifier;
}
function plannedCondition(sql: string): string {
  const prefix = 'INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (';
  const suffix = ') THEN 1 ELSE 0 END)';
  if (sql.startsWith(prefix) && sql.endsWith(suffix)) return sql.slice(prefix.length, sql.length - suffix.length);
  return sql;
}
export function assertion(db:SqlDatabase,id:string,step:string,query:string,args:(string|number|null)[]=[]){return nativeWorkflowWrite('wf_native_command_assertions_3', [id,step,...args, assertionIdentifier(query)]);}
/** Stage one approval-route snapshot check through the native route-check
 * kind. The Rust planner admits only its closed owner conditions and renders
 * from its own copy; an unknown producer check fails closed there. */
export function routeCheckAssertion(db:SqlDatabase,id:string,step:string,check:{query:string;args:(string|number|null)[]}={query:'',args:[]}){return nativeWorkflowWrite('wf_native_route_check_assertion', [id,step,...(check.args ?? []), check.query]);}
/** Package an owner-planned caller-unit guard for the native assertion writer. */
export function assertionPlan(db:SqlDatabase,id:string,step:string,plan:{sql:string;values:readonly unknown[];identifier?:string}){const condition=plannedCondition(plan.sql);if(plan.identifier!==undefined){if(!Object.prototype.hasOwnProperty.call(ASSERTION_CONDITIONS,plan.identifier)||ASSERTION_CONDITIONS[plan.identifier]!==condition)throw new ApiError(422,'WORKFLOW_COMMAND_ASSERTION_UNKNOWN','Review the Workflow owner guard request.');return nativeWorkflowWrite('wf_native_command_assertions_3', [id,step,...plan.values, plan.identifier]);}return nativeWorkflowWrite('wf_native_command_assertions_3', [id,step,...plan.values, assertionIdentifier(condition)]);}
