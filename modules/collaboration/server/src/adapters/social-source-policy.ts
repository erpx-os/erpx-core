

import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { handoverSourcesReadableSql } from '@erpx/operations-server/public/handover-policy';
import { nativeOperationsReadSql } from '@erpx/operations-server/public/native-operations-read';
import { pmsSourcesSql, pmsSourceReadableSql } from '@erpx/pms-server/public/pms/source-policy';

import { socialScopeKind } from '@erpx/collaboration-server/domain/social-source';

import { socialAssignmentAccessSql } from '@erpx/identity-access-server/public/collaboration-social-authorization';
import { socialProjectAudienceSql } from '@erpx/projects-server/public/project-read-projections';
import { nativeInboxSqlFragment } from './native-inbox-statements';

export async function sourceAccessSql(alias = 'p', currentAssignment?: string,viewer?:{userId:string;now:string}) {
    const audience = `    ${alias}.audience_kind IS NULL OR ${alias}.audience_kind IN ('company','branch','department')
    OR (${alias}.audience_kind='participants' AND EXISTS(
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=${alias}.id AND sp.user_id=a.user_id))
    OR (${alias}.audience_kind='team' AND EXISTS(
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id
      WHERE mt.id=${alias}.audience_id AND mt.company_id=${alias}.company_id
      AND NOT mt.organization_managed AND mm.user_id=a.user_id))
    OR (${alias}.audience_kind='project' AND EXISTS(
      ${socialProjectAudienceSql(alias)}))
`;
    const handover = alias === 'p' ? (await nativeOperationsReadSql('operations_rd_project_social_handover_sources_readable')).sql : handoverSourcesReadableSql(alias, 'a.user_id');
    const [pmsGuardHead, pmsGuardMid] = await Promise.all([nativeInboxSqlFragment('system', 'social_post_source_pms_guard_head'), nativeInboxSqlFragment('system', 'social_post_source_pms_guard_mid')]);
    const pmsGuard = (tail: string) => `${pmsGuardHead}${alias}${pmsGuardMid}${tail})`;
    return socialAssignmentAccessSql(alias, currentAssignment ? `AND (${pmsGuard('')} OR a.id=${currentAssignment})` : '', audience, `${handover} AND ${pmsGuard(`
    AND NOT EXISTS(SELECT 1 FROM (${pmsSourcesSql}) pr WHERE pr.id=ps.source_id
      AND pr.company_id=${alias}.company_id AND ${pmsSourceReadableSql("pr", 'a.user_id', 'a.id')})`)}`,viewer);
}
export async function socialPostScope(actor: Pick<WorkContext, "companyId" | "userId" | "branchId" | "departmentId"> & Partial<Pick<WorkContext, "assignmentId">>, alias = "p") {
    const now = Date.now(), base = `${alias}.company_id=? AND ${alias}.state='published' AND ${await sourceAccessSql(alias, actor.assignmentId ? "?::text" : undefined)}`;
    const values = [actor.companyId, actor.userId, now, now, ...(actor.assignmentId ? [actor.assignmentId] : [])];
    return socialScopeKind(actor) === 'department'
        ? { sql: `${base} AND (${alias}.department_id=? OR (${alias}.department_id IS NULL AND (${alias}.branch_id IS NULL OR ${alias}.branch_id=?)))`, bindings: [...values, actor.departmentId, actor.branchId] }
        : { sql: `${base} AND (${alias}.branch_id IS NULL OR ?::text IS NULL OR ${alias}.branch_id=?)`, bindings: [...values, actor.branchId, actor.branchId] };
}
