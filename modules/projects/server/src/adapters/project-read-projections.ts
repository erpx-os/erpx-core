import {staffProjectByRefHead} from './read-tail-r34';
import {memberExistsSql} from './read-tail-r38';
import contract from './project-read-projections.json' with {type:'json'};
const fill = (template: string, slot: string, value: string) => template.split(slot).join(value);
/** Owner facts used inside existing joined task and handover snapshots. */
export function projectTaskOwnerSql(task:string,user:string){return `EXISTS(${staffProjectByRefHead('1','hp',`${task}.project_id`,`${task}.company_id`,' ','\n      ')} AND iam_same_person(hp.owner_user_id,${user},${task}.company_id))`;}
export function projectTaskMemberSql(task:string,user:string){return fill(fill(contract.taskMember,'{task}',task),'{user}',user);}
/** Byte-identical owner-or-member scope with column-ref viewer aliases shared by
 * the Projects social audience, social purchase, evaluation source and audience
 * statement reads. Only the aliases, id column and EXISTS gap vary; the source
 * relation and bind order stay exactly as in the former inline copies. */
export const projectOwnerOrMemberColumnSql = (project: string, user: string, member: string, id = 'id', gap = '') =>
    `(${project}.owner_user_id=${user} OR ${memberExistsSql(gap, member, project, id, user)})`;
export function projectHandoverSourceSql(post:string,user:string){return `${staffProjectByRefHead('1','hp','hs.source_id',`${post}.company_id`)}
          AND (iam_same_person(hp.owner_user_id,${user},hp.company_id)
            OR ${memberExistsSql('', 'hm', 'hp', 'id', user)})`;}

export function socialProjectAudienceSql(alias:string){return `${staffProjectByRefHead('1','pr',`${alias}.audience_id`,`${alias}.company_id`)}
      AND ${projectOwnerOrMemberColumnSql('pr','a.user_id','pm','id','\n        ')}`;}
