import 'server-only';
import {identityVerifiedContextProjections} from '@erpx/organization-server/public/identity-access-verified-context-projections';
import {identitySnapshotSources} from '@erpx/people-payroll-server/public/identity-snapshot-sources';
import {iamMemberVersionProbeSql} from './read-tail-family-r34';
import {hrSeatExistsSql} from './read-tail-family-r35';
import {revokedSessionHeadSql} from './read-tail-family-r36';
import {identitySourceSql} from './native-control-read-plan';

/** Fixed server-owned authorization row alias only. It validates the stored
 * original minimal StaffActor, never selects a replacement role/session. */
export async function queuedSocialReplyAuthorityPredicate(){
 const organization=identityVerifiedContextProjections(),people=identitySnapshotSources();
 const row='pending',actor=`(CASE WHEN pg_input_is_valid(${row}.actor_json,'jsonb') THEN ${row}.actor_json::jsonb ELSE '{}'::jsonb END)`,iam=`(${actor}->'iam')`,context=`(${actor}->'authority')`,now='floor(extract(epoch FROM clock_timestamp())*1000)::bigint';
 const user=`(${actor}->>'userId')`,company=`${row}.company_id`,assignment=`(${actor}->>'assignmentId')`,session=`(${context}->>'sessionId')`,number=(value:string)=>`(CASE WHEN ${value} ~ '^[0-9]{1,15}$' THEN (${value})::bigint END)`,version=number(`${iam}->>'queuedAssignmentVersion'`);
 return `${actor}->>'companyId'=${company} AND ${actor}->>'userId'=${row}.actor_id AND ${assignment} IS NOT NULL AND ${version}>0 AND ${await identitySourceSql('pc_queued_social_assignment_exists')}
 AND NOT EXISTS(${await revokedSessionHeadSql(`${session}`, `${company}`, `${user}`, 'aliased-session-first')})
 AND (${iam}->>'identityVersion' IS NULL OR COALESCE((${await iamMemberVersionProbeSql('interp',company,user)}),0)=${number(`${iam}->>'identityVersion'`)})
 AND (${iam}->>'emergencyUntil' IS NULL OR ${number(`${iam}->>'emergencyUntil'`)}>${now})
 AND (${context} IS NULL OR ${context}='null'::jsonb OR ${await identitySourceSql('pc_queued_social_active_context_exists')})
 AND (${iam}->>'hrAppointmentVersion' IS NULL OR EXISTS(${await hrSeatExistsSql(organization.iam_store_authority_seats_s_from,people.iam_store_hr_people_p_join,people.iam_store_hr_engagements_e_join)} WHERE s.company_id=${company} AND s.kind='hr' AND s.scope_id=${company} AND s.version=${number(`${iam}->>'hrAppointmentVersion'`)} AND s.effective_at<=${now} AND iam_same_person(p.user_id,${user},s.company_id)))`;
}
