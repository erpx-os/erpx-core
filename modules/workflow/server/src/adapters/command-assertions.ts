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
export function assertionPlan(db:SqlDatabase,id:string,step:string,plan:{sql:string;values:readonly unknown[]}){return nativeWorkflowWrite('wf_native_command_assertions_3', [id,step,...plan.values, assertionIdentifier(plannedCondition(plan.sql))]);}
