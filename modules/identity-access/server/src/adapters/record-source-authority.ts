export async function assignmentReadSql(alias: string, permission: string) {
    return `${await identitySourceSql('pc_guard_assignment_read_head')}${alias}.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'${permission}')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=${alias}.branch_id OR g.scope_kind='department' AND g.scope_node_id=${alias}.department_id))`;
}

import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {revokedSessionProbeSql} from './iam-probe-sql';
import {iamMemberVersionProbeSql} from './read-tail-family-r34';
import {hrSeatExistsSql} from './read-tail-family-r35';
import {identitySourceSql} from './native-control-read-plan';
import {identityVerifiedContextProjections} from '@erpx/organization-server/public/identity-access-verified-context-projections';
import {identitySnapshotSources} from '@erpx/people-payroll-server/public/identity-snapshot-sources';
const organization=identityVerifiedContextProjections(),people=identitySnapshotSources();
export type WorkforceSourcePermission='leave.evidence.read'|'people.time.manage'|'people.compensation.read'|'people.compensation.payroll'|'people.manage'|'roster.read'|'roster.manage'|'roster.approve';
/** Args-only twin of currentAssignmentReadScope for native-kind consumers
 * that never read the composed where text; binds keep the exact helper order
 * and a denied permission yields no binds. */
export function currentAssignmentReadScopeArgs(actor:StaffActor,permission?:WorkforceSourcePermission){
 if(permission&&!hasPermission(actor,permission))return [] as (string|number|null)[];
 const iam=actor.iam,authority=actor.authority;
 const args:(string|number|null)[]=[actor.assignmentId,actor.userId,actor.role,authority?.assignmentVersion??iam?.queuedAssignmentVersion??null,authority?.assignmentVersion??iam?.queuedAssignmentVersion??null,iam?.roleRevision??null,iam?.roleRevision??null,authority?.sessionId??null,actor.companyId,actor.userId,iam?.identityVersion??null,actor.companyId,actor.userId,iam?.identityVersion??null,iam?.emergencyUntil??null,iam?.emergencyUntil??null];
 if(authority)args.push(authority.sessionId,actor.companyId,actor.userId,actor.assignmentId,authority.revision,authority.assignmentVersion);
 if(iam?.hrAppointmentVersion!==undefined)args.push(actor.companyId,actor.companyId,iam.hrAppointmentVersion,actor.userId);
 return args;
}
/** The alias is a closed owner scope, never caller-supplied SQL. This is the
 * read equivalent of current Work-context and IAM command guards, in the same
 * statement as the source and LIMIT. Permission-free employee access still
 * requires the exact current principal, assignment and selected scope. */
export async function currentAssignmentReadScope(actor:StaffActor,alias:'workforce_actor_scope',permission?:WorkforceSourcePermission){
 if(permission&&!hasPermission(actor,permission))return {where:'FALSE',args:[] as (string|number|null)[]};
 const iam=actor.iam,authority=actor.authority,now='floor(extract(epoch FROM clock_timestamp())*1000)::bigint';
 const args=currentAssignmentReadScopeArgs(actor,permission);
 let where=`${await identitySourceSql('pc_guard_actor_scope_base')}${permission?` AND iam_role_allows(g.role,g.company_id,'${permission}')`:''})
 AND NOT EXISTS(${await revokedSessionProbeSql('?','?','?')})
 AND (?::integer IS NULL OR COALESCE((${await iamMemberVersionProbeSql('plain')}),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>${now})`;
 if(authority){where+=` AND ${await identitySourceSql('pc_guard_actor_scope_authority')}`;}
 if(iam?.hrAppointmentVersion!==undefined){where+=` AND EXISTS(${await hrSeatExistsSql(organization.iam_store_authority_seats_s_from,people.iam_store_hr_people_p_join,people.iam_store_hr_engagements_e_join)} WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=${now} AND iam_same_person(p.user_id,?,s.company_id))`;}
 return {where,args};
}
