import { socialDepartmentBranchSql } from '@erpx/organization-server/public/collaboration-read-projections';
import { identitySourceSql } from './native-control-read-plan'; /** Owner-native assignment fence receives only owner-native social source projections. */
export async function socialAssignmentAccessSql(alias: string, currentAssignmentFence: string, audience: string, postSources: string, viewer?:{userId:string;now:string}) {
    if(viewer&&!Object.values(viewer).every(value=>/^[a-z_][a-z_0-9]*\.[a-z_][a-z_0-9]*$/.test(value)))throw new Error('SOCIAL_VIEWER_IDENTIFIER_REQUIRED');
    return `${await identitySourceSql('pc_guard_social_assignment_head')}${viewer?.userId??'?'} AND a.company_id=${alias}.company_id AND a.revoked_at IS NULL AND a.valid_from<=${viewer?.now??'?'} AND a.valid_until>${viewer?.now??'?'} AND (
    (${alias}.branch_id IS NULL AND ${alias}.department_id IS NULL)
    OR (${alias}.department_id IS NOT NULL AND a.scope_kind='department' AND a.scope_node_id=${alias}.department_id)
    OR (${alias}.department_id IS NULL AND ${alias}.branch_id IS NOT NULL AND (
      a.scope_kind='holding'
      OR (a.scope_kind='branch' AND a.scope_node_id=${alias}.branch_id)
      OR (a.scope_kind='department' AND ${socialDepartmentBranchSql(alias)})
    ))
  ) AND (
${audience}  ) ${currentAssignmentFence}
  AND ${postSources})`;
}
