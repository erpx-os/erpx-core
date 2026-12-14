

import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { handoverSourcesReadableSql } from '@erpx/operations-server/public/handover-policy';
import { nativeOperationsReadSql } from '@erpx/operations-server/public/native-operations-read';
import { pmsSourcesSql, pmsSourceReadableSql } from '@erpx/pms-server/public/pms/source-policy';

import { socialScopeKind } from '@erpx/collaboration-server/domain/social-source';

import { socialAssignmentAccessSql } from '@erpx/identity-access-server/public/collaboration-social-authorization';
import { socialProjectAudienceSql } from '@erpx/projects-server/public/project-read-projections';
import { nativeInboxSqlFragment } from './native-inbox-statements';

export async function sourceAccessSql(alias = 'p', currentAssignment?: string,viewer?:{userId:string;now:string}) {
    const [participantsHead, participantsTail, participantsArm, teamHead, teamMid, teamTail, teamArm, projectArm, pmsTailHead, pmsTailMid, pmsTailCompany, pmsGuardHead, pmsGuardMid] = await Promise.all([nativeInboxSqlFragment('system', 'social_source_access_participants_head'), nativeInboxSqlFragment('system', 'social_source_access_participants_tail'), nativeInboxSqlFragment('system', 'social_source_access_audience_participants_arm'), nativeInboxSqlFragment('system', 'social_source_access_team_head'), nativeInboxSqlFragment('system', 'social_source_access_team_mid'), nativeInboxSqlFragment('system', 'social_source_access_team_tail'), nativeInboxSqlFragment('system', 'social_source_access_audience_team_arm'), nativeInboxSqlFragment('system', 'social_source_access_audience_project_arm'), nativeInboxSqlFragment('system', 'social_source_access_pms_tail_head'), nativeInboxSqlFragment('system', 'social_source_access_pms_tail_mid'), nativeInboxSqlFragment('system', 'social_source_access_pms_tail_company'), nativeInboxSqlFragment('system', 'social_post_source_pms_guard_head'), nativeInboxSqlFragment('system', 'social_post_source_pms_guard_mid')]);
    const projectAudience = await socialProjectAudienceSql(alias);
    const audience = `    ${alias}.audience_kind IS NULL OR ${alias}.audience_kind IN ('company','branch','department')
    OR (${alias}${participantsArm}${participantsHead}${alias}${participantsTail}
    OR (${alias}${teamArm}${teamHead}${alias}${teamMid}${alias}${teamTail}
    OR (${alias}${projectArm}${projectAudience}))
`;
    const handover = alias === 'p' ? (await nativeOperationsReadSql('operations_rd_project_social_handover_sources_readable')).sql : await handoverSourcesReadableSql(alias, 'a.user_id');
    const pmsGuard = (tail: string) => `${pmsGuardHead}${alias}${pmsGuardMid}${tail})`;
    const pmsReadable = await pmsSourceReadableSql("pr", 'a.user_id', 'a.id');
    return socialAssignmentAccessSql(alias, currentAssignment ? `AND (${pmsGuard('')} OR a.id=${currentAssignment})` : '', audience, `${handover} AND ${pmsGuard(`${pmsTailHead}${pmsSourcesSql}${pmsTailMid}${alias}${pmsTailCompany}${pmsReadable})`)}`,viewer);
}
export async function socialPostScope(actor: Pick<WorkContext, "companyId" | "userId" | "branchId" | "departmentId"> & Partial<Pick<WorkContext, "assignmentId">>, alias = "p") {
    const now = Date.now(), base = `${alias}.company_id=? AND ${alias}.state='published' AND ${await sourceAccessSql(alias, actor.assignmentId ? "?::text" : undefined)}`;
    const values = [actor.companyId, actor.userId, now, now, ...(actor.assignmentId ? [actor.assignmentId] : [])];
    return socialScopeKind(actor) === 'department'
        ? { sql: `${base} AND (${alias}.department_id=? OR (${alias}.department_id IS NULL AND (${alias}.branch_id IS NULL OR ${alias}.branch_id=?)))`, bindings: [...values, actor.departmentId, actor.branchId] }
        : { sql: `${base} AND (${alias}.branch_id IS NULL OR ?::text IS NULL OR ${alias}.branch_id=?)`, bindings: [...values, actor.branchId, actor.branchId] };
}
