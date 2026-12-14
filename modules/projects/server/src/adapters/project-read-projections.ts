import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeProjectFragment } from './native-projects-read';

/** Closed native fragment fetchers for the retired fam2 fill renderers.
 * Every production instantiation is registered byte-exact in the Rust
 * planner (`native_read_sql.rs`); any other alias or user slot fails
 * closed. Callers compose the returned text into their own statement. */

const unavailable = (): never => {
  throw new ApiError(503, 'PROJECTS_NATIVE_READ_UNAVAILABLE', 'The native Projects read service is unavailable.');
};

const fetchKind = (kinds: ReadonlyMap<string, string>, key: string): Promise<string> => {
  const kind = kinds.get(key);
  if (!kind) return unavailable();
  return nativeProjectFragment(kind);
};

const TASK_OWNER = new Map([['ht|a.user_id', 'projects_rd_fragment_task_owner_ht']]);
const TASK_MEMBER = new Map([['ht|a.user_id', 'projects_rd_fragment_task_member_ht']]);
const HANDOVER = new Map([
  ['p|a.user_id', 'projects_rd_fragment_handover_p'],
  ['social_stories|a.user_id', 'projects_rd_fragment_handover_social_stories'],
  ['hp|a.user_id', 'projects_rd_fragment_handover_hp'],
]);
const SOCIAL_AUDIENCE = new Map([
  ['p', 'projects_rd_fragment_social_audience_p'],
  ['social_stories', 'projects_rd_fragment_social_audience_social_stories'],
]);
const OWNER_MEMBER = new Map([
  ['audience_project|social_purchase_actor.user_id|m|id|', 'projects_rd_fragment_owner_member_audience'],
  ['pr|a.user_id|pm|id|\n        ', 'projects_rd_fragment_owner_member_pr'],
]);

/** Owner facts used inside existing joined task and handover snapshots. */
export async function projectTaskOwnerSql(task: string, user: string): Promise<string> {
  return fetchKind(TASK_OWNER, `${task}|${user}`);
}

export async function projectTaskMemberSql(task: string, user: string): Promise<string> {
  return fetchKind(TASK_MEMBER, `${task}|${user}`);
}

export async function projectHandoverSourceSql(post: string, user: string): Promise<string> {
  return fetchKind(HANDOVER, `${post}|${user}`);
}

export async function socialProjectAudienceSql(alias: string): Promise<string> {
  return fetchKind(SOCIAL_AUDIENCE, alias);
}

/** Byte-identical owner-or-member scope for the two closed production
 * tuples (audience predicate and social audience probe). */
export async function projectOwnerOrMemberColumnSql(
  project: string,
  user: string,
  member: string,
  id = 'id',
  gap = '',
): Promise<string> {
  return fetchKind(OWNER_MEMBER, `${project}|${user}|${member}|${id}|${gap}`);
}
