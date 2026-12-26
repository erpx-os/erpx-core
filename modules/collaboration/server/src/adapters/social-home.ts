import{nativeSocialUploadReadRepository}from '@erpx/collaboration-server/adapters/social-home-read';
import { cachedHomeRead } from "@erpx/work-projection-server/public/home-cache";
import 'server-only';
import { z } from 'zod';
import type { Actor } from '@erpx/collaboration-server/domain/social-home';
import type { StaffActor } from '@erpx/operations-server/public/staff-policy';
import type { PostRow } from '@erpx/collaboration-server/domain/social-source';
import { postDraftSchema, type PostDraft, type PostSource, type CommentRow, type PostPurpose, type PostContent } from '@erpx/collaboration-server/domain/social-home';
import type { Mention } from '@erpx/collaboration-server/domain/social-text';
import { readListPageRows } from '@erpx/work-projection-server/public/list-page';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import {replayCommand} from '@erpx/workflow-server/public/commands';
import { nativeCollaborationCommit } from '@erpx/collaboration-server/adapters/native-command-commit';
import {sourceAccessSql} from '@erpx/collaboration-server/public/social-source-policy';
import {readablePost,sourceGuard} from '@erpx/collaboration-server/public/social-source';
import {getTask} from '@erpx/operations-server/public/staff-task-read';
import { getProject } from '@erpx/projects-server/public/staff-projects';
import { readablePmsSource, pmsSourceLink } from '@erpx/pms-server/public/pms/source';
import { notification, authorityGuard, requireCompanyAuthority } from '@erpx/operations-server/public/staff-policy';
import { validateMentions, textStatements } from '@erpx/collaboration-server/public/social-text';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { createSocialHomeApplication, type SocialHomeRepository } from '@erpx/collaboration-server/application/social-home';
import { nativeOwnerWriteDescriptor } from '@erpx/collaboration-server/adapters/native-owner-write';
import { collaborationHomeSources as pms } from '@erpx/pms-server/public/collaboration-home-sources';
import { collaborationHomeSources as organization } from '@erpx/organization-server/public/collaboration-home-sources';
import { collaborationHomeSources as projects } from '@erpx/projects-server/public/collaboration-home-sources';
import {socialProjectAudienceOptions} from '@erpx/projects-server/public/collaboration-home-sources';
import { collaborationHomeSources as identity_access } from '@erpx/identity-access-server/public/collaboration-home-sources';
import { collaborationHomeSources as files } from '@erpx/files-server/public/collaboration-home-sources';
import { collaborationHomeSources as agent } from '@erpx/agent-server/public/collaboration-home-sources';
import { collaborationHomeSources as operations } from '@erpx/operations-server/public/collaboration-home-sources';
import {handoverAcknowledgements} from '@erpx/operations-server/public/handover-acknowledgement-read';
import {workSocialReadScope,workSocialPresentation} from '@erpx/collaboration-server/public/work-social-read-policy';
import {withWorkSocialCommand} from '@erpx/collaboration-server/adapters/work-social-purchases';
import {nativeCollaborationGuard,nativeOwnerReadAll,nativeOwnerReadFirst} from './native-owner-read';
async function inward<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof ApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function exposed<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
function application(db: SqlDatabase,purchase:Awaited<ReturnType<typeof workSocialReadScope>>={prefix:'',where:'TRUE',args:[],prefixKey:'pa:open:0',whereKey:'ws:open'},audienceProjects?:Awaited<ReturnType<typeof socialProjectAudienceOptions>>,cookie?:string|null) {
    const repository: SocialHomeRepository<SqlStatement> = { async teams(companyId: string, userId: string) {
            return nativeOwnerReadAll<{ id: string; name: string }>(db, companyId, 'social_home_teams', [companyId, userId]);
        }, guardTeamAudience(key: string, value: "audience-team", id: string, companyId: string, userId: string) {
            return nativeCollaborationGuard(db, companyId, 'social_home_team_audience_guard', key, value, [id, companyId, userId]);
        }, draft(...args){return nativeSocialUploadReadRepository(db).draft(...args);}, publishedComment(...args){return nativeSocialUploadReadRepository(db).publishedComment(...args);}, editDraft(...args){return nativeSocialUploadReadRepository(db).draft(...args);}, async commentDraftExists(id: string) { return nativeOwnerReadFirst<Record<string, unknown>>(db, 'system', 'social_home_draft_comment_exists', [id]); }, async richDraftExists(id: string) { return nativeOwnerReadFirst<Record<string, unknown>>(db, 'system', 'social_home_draft_rich_exists', [id]); }, guardDraftVersion(key: string, value: "draft-version", id: string, userId: string, expectedVersion: number) {
            return nativeCollaborationGuard(db, 'system', 'social_home_draft_version_guard', key, value, [id, userId, expectedVersion]);
        }, updateDraft(body: string, branch: string | null, department: string | null, value: "company" | "branch" | "department" | "participants" | "team" | "project" | null, audienceId: string | null, value2: string, value3: string, purpose: "update" | "plan" | "blocker" | "handover" | "announcement", value4: string, value5: string | null, value6: string | null, now: number, id: string) {
            return nativeOwnerWriteDescriptor(db, 'social_home_draft_update', [body, branch, department, value, audienceId, value2, value3, purpose, value4, value5, value6, now, id]);
        }, prepareDraft(recordId: string, userId: string, companyId: string, branch: string | null, body: string, now: number, now2: number, department: string | null, value: "company" | "branch" | "department" | "participants" | "team" | "project" | null, audienceId: string | null, value2: string, value3: string, purpose: "update" | "plan" | "blocker" | "handover" | "announcement", value4: string, value5: string | null, value6: string | null) {
            return nativeOwnerWriteDescriptor(db, 'social_home_draft_prepare', [recordId, userId, companyId, branch, body, now, now2, department, value, audienceId, value2, value3, purpose, value4, value5, value6]);
        }, async publishDraft(id: string, companyId: string, userId: string) {
            return nativeOwnerReadFirst<PostDraft>(db, companyId, 'social_home_draft_publish_read', [id, companyId, userId]);
        }, guardPublishDraft(key: string, value: "draft", id: string, userId: string, version: number) {
            return nativeCollaborationGuard(db, 'system', 'social_home_draft_version_guard', key, value, [id, userId, version]);
        }, preparePost(postId: string, userId: string, name: string, companyId: string, branch_id: string | null, body: string, key: string, now: number, now2: number, department_id: string | null, audience_kind: "company" | "branch" | "department" | "participants" | "team" | "project", audience_id: string | null, purpose: "update" | "plan" | "blocker" | "handover" | "announcement", value: string, content_json: string | null, rich_content_json: string | null) {
            return nativeOwnerWriteDescriptor(db, 'social_home_post_prepare', [postId, userId, name, companyId, branch_id, body, key, now, now2, department_id, audience_kind, audience_id, purpose, value, content_json, rich_content_json]);
        }, prepareParticipant(postId: string, userId: string) { return nativeOwnerWriteDescriptor(db, 'social_home_participant_prepare', [postId, userId]); }, prepareSource(postId: string, ordinal: number, kind: "staff_task" | "staff_project" | "pms_record", id: string) {
            return nativeOwnerWriteDescriptor(db, 'social_home_source_prepare', [postId, ordinal, kind, id]);
        }, bindPublishedDraft(postId: string, now: number, id: string) {
            return nativeOwnerWriteDescriptor(db, 'social_home_draft_bind_published', [postId, now, id]);
        }, prepareAuthorFollow(userId: string, postId: string, now: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_follow_prepare', [userId, postId, now]);
        }, async ancestors(postId: string, ids: string[]) {
            return nativeOwnerReadAll<CommentRow>(db, 'system', 'social_home_comment_ancestors', [postId, JSON.stringify(ids)]);
        }, async posts(ids: string[], companyId: string, userId: string, now: number, now2: number, assignmentId: string) {
            return nativeOwnerReadAll<PostRow & {
                audience_name: string | null;
                audience_count: number;
            }>(db, companyId, 'social_home_posts_by_ids', [...purchase.args, ...ids, companyId, userId, now, now2, assignmentId], { ctePrefix: purchase.prefixKey, runtimePredicate: purchase.whereKey });
        }, async comments(allowed: string[], commentLimit: number) {
            return nativeOwnerReadAll<CommentRow>(db, 'system', 'social_home_comments_by_posts', [JSON.stringify(allowed), commentLimit]);
        }, async counts(userId: string, userId2: string, allowed: string[]) {
            return nativeOwnerReadAll<{
                id: string;
                commentCount: number;
                appreciationCount: number;
                appreciated: number;
                followed: number;
            }>(db, 'system', 'social_home_post_counts_by_posts', [userId, userId2, JSON.stringify(allowed)]);
        }, async origins(allowed: string[]) {
            return nativeOwnerReadAll<{
                post_id: string;
                task_id: string;
            }>(db, 'system', 'social_home_task_origins_by_posts', [JSON.stringify(allowed)]);
        }, async replies(allowed: string[]) {
            return nativeOwnerReadAll<{
                post_id: string;
                id: string;
                owner_type: "post" | "comment";
                owner_id: string;
                state: string;
                error: string | null;
                error_code: string | null;
                actor_id: string;
                requester_name: string | null;
                attempt: number;
                reply_id: string;
            }>(db, 'system', 'social_home_replies_by_posts', [JSON.stringify(allowed)]);
        }, async sources(allowed: string[]) {
            return nativeOwnerReadAll<{
                post_id: string;
                source_kind: PostSource["kind"];
                source_id: string;
                ordinal: number;
            }>(db, 'system', 'social_home_sources_by_posts', [JSON.stringify(allowed)]);
        }, async feedIds(companyId: string, userId: string, now: number, now2: number, assignmentId: string, branchId: string | null, branchId2: string | null, value: string | null, value2: string | null, value3: number, value4: number, value5: string, value6: 0 | 1, userId2: string, value7: string | null, value8: string | null, value9: string | null, value10: string | null, value11: string | null, value12: "update" | "plan" | "blocker" | "handover" | "announcement" | null, value13: "update" | "plan" | "blocker" | "handover" | "announcement" | null, value14: string | null, value15: string | null, value16: "conversations" | "milestones" | null, value17: "conversations" | "milestones" | null, value18: "conversations" | "milestones" | null, limit: number) {
            return nativeOwnerReadAll<{
                id: string;
            }>(db, companyId, 'social_home_feed_ids', [...purchase.args, companyId, userId, now, now2, assignmentId, branchId, branchId2, value, value2, value3, value4, value5, value6, userId2, value7, value8, value9, value10, value11, value12, value13, value14, value15, value16, value17, value18, limit], { ctePrefix: purchase.prefixKey, runtimePredicate: purchase.whereKey });
        }, async revisionAuthor(id: string, companyId: string, userId: string, now: number, now2: number) {
            return nativeOwnerReadFirst<{
                author_id: string;
            }>(db, companyId, 'social_home_revision_author', [...purchase.args, id, companyId, userId, now, now2], undefined, { ctePrefix: purchase.prefixKey, runtimePredicate: purchase.whereKey });
        }, async revisions(id: string) {
            return nativeOwnerReadAll<{
                prior_version: number;
                action: "edit" | "retract";
                body: string;
                created_at: number;
            }>(db, 'system', 'social_home_revisions', [id]);
        }, async hiddenReplayAccess(id: string, companyId: string, userId: string, now: number, now2: number, value: string[], hasAssignment: boolean) { return nativeOwnerReadFirst(db, companyId, hasAssignment ? 'social_home_hidden_replay_access_with_assignment' : 'social_home_hidden_replay_access', [...purchase.args, id, companyId, userId, now, now2, ...value], undefined, { ctePrefix: purchase.prefixKey, runtimePredicate: purchase.whereKey }); }, async comment(commentId: string, id: string) {
            return nativeOwnerReadFirst<{
                author_id: string;
                author_kind: string;
                state: string;
                version: number;
                rich_content_json: string | null;
                mentions_json: string;
            }>(db, 'system', 'social_home_comment', [commentId, id]);
        }, async ownAgentReply(id: string, userId: string, commentId: string) {
            return nativeOwnerReadFirst<Record<string, unknown>>(db, 'system', 'social_home_own_agent_reply', [id, userId, commentId]);
        }, guardCommentAuthor(key: string, value: "comment-author", commentId: string, id: string, userId: string, version: number) {
            return nativeCollaborationGuard(db, 'system', 'social_home_comment_author_guard', key, value, [commentId, id, userId, version]);
        }, clearCommentMentions(commentId: string) { return nativeOwnerWriteDescriptor(db, 'social_home_comment_mentions_clear', [commentId]); }, clearCommentTopics(commentId: string) { return nativeOwnerWriteDescriptor(db, 'social_home_comment_topics_clear', [commentId]); }, updateComment(body: string, value: string, value2: string, now: number, key: string, commentId: string, id: string, userId: string, version: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_comment_update', [body, value, value2, now, key, commentId, id, userId, version]);
        }, prepareAgentMention(commentId: string, kind: "record" | "person" | "agent", targetId: string, label: string, userId: string, now: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_comment_mention_prepare', [commentId, kind, targetId, label, userId, now]);
        }, guardCommentRemoval(key: string, value: "comment-author", commentId: string, id: string, version: number, userId: string, userId2: string) {
            return nativeCollaborationGuard(db, 'system', 'social_home_comment_removal_guard', key, value, [commentId, id, version, userId, userId2]);
        }, removeComment(now: number, key: string, commentId: string, id: string, version: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_comment_remove', [now, key, commentId, id, version]);
        }, prepareRevision(value: string, id: string, version: number, action: "edit" | "retract", body: string, content_json: string | null, rich_content_json: string | null, mentions_json: string, userId: string, now: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_revision_prepare', [value, id, version, action, body, content_json, rich_content_json, mentions_json, userId, now]);
        }, retract(now: number, now2: number, id: string, userId: string, version: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_post_retract', [now, now2, id, userId, version]);
        }, guardEditUpload(key: string, value: "edit-upload-draft", editDraftId: string, userId: string, companyId: string, id: string, version: number) {
            return nativeCollaborationGuard(db, 'system', 'social_home_edit_upload_guard', key, value, [editDraftId, userId, companyId, id, version]);
        }, clearPostMentions(id: string) { return nativeOwnerWriteDescriptor(db, 'social_home_post_mentions_clear', [id]); }, clearPostTopics(id: string) { return nativeOwnerWriteDescriptor(db, 'social_home_post_topics_clear', [id]); }, updatePost(body: string, value: string, value2: string | null, value3: string, now: number, now2: number, id: string, userId: string, version: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_post_update', [body, value, value2, value3, now, now2, id, userId, version]);
        }, bindEditUpload(value: number, now: number, editDraftId: string) {
            return nativeOwnerWriteDescriptor(db, 'social_home_edit_draft_bind', [value, now, editDraftId]);
        }, prepareMention(id: string, kind: "record" | "person" | "agent", targetId: string, label: string, userId: string, now: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_post_mention_prepare', [id, kind, targetId, label, userId, now]);
        }, prepareTopic(tag: string, userId: string, now: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_topic_prepare', [tag, userId, now]);
        }, preparePostTopic(id: string, tag: string) {
            return nativeOwnerWriteDescriptor(db, 'social_home_post_topic_prepare', [id, tag]);
        }, prepareEditNotification(value: string, user: string, now: number, id: string, user2: string, now2: number, now3: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_edit_notification', [value, user, now, id, user2, now2, now3], { predicate: sourceAccessSql() });
        }, guardCommentUpload(key: string, value: "comment-upload", commentDraftId: string, userId: string, id: string) { return nativeCollaborationGuard(db, 'system', 'social_home_comment_upload_guard', key, value, [commentDraftId, userId, id]); }, async parentComment(parentCommentId: string, id: string) {
            return nativeOwnerReadFirst<{
                id: string;
                author_id: string;
                parent_comment_id: string | null;
            }>(db, 'system', 'social_home_parent_comment', [parentCommentId, id]);
        }, guardParentComment(key: string, value: "reply-parent", id: string, id2: string) {
            return nativeCollaborationGuard(db, 'system', 'social_home_parent_comment_guard', key, value, [id, id2]);
        }, prepareComment(value: string, id: string, userId: string, name: string, body: string, key: string, now: number, now2: number, value2: string, value3: string | null, value4: string | null, value5: string | null) {
            return nativeOwnerWriteDescriptor(db, 'social_home_comment_prepare', [value, id, userId, name, body, key, now, now2, value2, value3, value4, value5]);
        }, bindCommentDraft(value: string, now: number, commentDraftId: string) {
            return nativeOwnerWriteDescriptor(db, 'social_home_comment_draft_bind', [value, now, commentDraftId]);
        }, prepareReplyNotification(value: string, author_id: string, now: number, id: string, author_id2: string, now2: number, now3: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_reply_notification', [value, author_id, now, id, author_id2, now2, now3], { predicate: sourceAccessSql() });
        }, prepareAppreciation(id: string, userId: string, now: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_reaction_prepare', [id, userId, now]);
        }, removeAppreciation(id: string, userId: string) {
            return nativeOwnerWriteDescriptor(db, 'social_home_reaction_remove', [id, userId]);
        }, prepareFollow(userId: string, id: string, now: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_follow_prepare', [userId, id, now]);
        }, removeFollow(userId: string, id: string) {
            return nativeOwnerWriteDescriptor(db, 'social_home_follow_remove', [userId, id]);
        }, prepareReport(value: string, id: string, userId: string, value2: string, now: number) {
            return nativeOwnerWriteDescriptor(db, 'social_home_report_prepare', [value, id, userId, value2, now]);
        }, moderate(now: number, id: string) {
            return nativeOwnerWriteDescriptor(db, 'social_home_post_moderate', [now, id]);
        }, ...pms(db), ...organization(db), ...projects(db), ...identity_access(db), ...files(db), ...agent(db), ...operations(db),...(audienceProjects?{projects:async()=>({results:audienceProjects})}:{}) };
    return createSocialHomeApplication<SqlStatement>({ repository, commands: { replay: (...args) => inward(() => replayCommand(db, ...args)), commit: (...args) => inward(() => nativeCollaborationCommit(db, ...args)) }, clock: { now: () => Date.now() }, identifiers: { next: () => crypto.randomUUID() }, commentsPage: (actor, id, cursor) => readListPageRows<CommentRow & {
            page_key: string;
        }>({ scope: [actor.companyId, actor.userId, id], cursor, limit: 20, descending: true }, async ({ cursor: pageCursor, limit }) => (await nativeOwnerReadAll<CommentRow & { page_key: string }>(db, 'system', pageCursor ? 'social_home_comments_page_cursor' : 'social_home_comments_page', pageCursor ? [id, pageCursor.key, pageCursor.id, limit] : [id, limit])).results), getTask: (...args) => inward(() => getTask(db, ...args)), getProject: (...args) => inward(() => getProject(db, ...args)), readablePmsSource: (...args) => inward(() => readablePmsSource(db, ...args)), pmsSourceLink, readablePost: (...args) => inward(() => readablePost(db, ...args)), sourceGuard: (...args) => sourceGuard(db, ...args), notification: async (...args) => await notification(db, ...args), authorityGuard: (...args) => authorityGuard(db, ...args), requireCompanyAuthority: (...args) => inward(() => requireCompanyAuthority(db, ...args)), validateMentions: (mentionActor,body,input,mentionCookie) => inward(() => validateMentions(db, mentionActor, body, input, mentionCookie ?? cookie)), textStatements: (...args) => textStatements(db, ...args) });
}
export async function socialAudienceOptions(db: SqlDatabase, actor: Actor) {
  // Reauthorize actual Project rows before a cache hit; the exact current
  // display rows also partition cached options across membership/access changes.
  const audienceProjects=await socialProjectAudienceOptions(db,actor);
  return cachedHomeRead(actor, db, "audience", {projects:audienceProjects},
    () => exposed(() => application(db,undefined,audienceProjects).socialAudienceOptions(actor)),
    { complete: value => Array.isArray(value.audiences) && Array.isArray(value.branches) });
}

export function savePostDraft(db: SqlDatabase, actor: Actor, id: string | null, input: z.infer<typeof postDraftSchema>, key: string, cookie?: string | null) { return withWorkSocialCommand(db,actor,{key,operation:'social.draft.save',type:'draft',id:id??`post-draft-${key}`,sources:input.sources,audienceProjectId:input.audience?.kind==='project'?input.audience.id:null,purpose:'new-work'},tx=>exposed(() => application(tx,undefined,undefined,cookie).savePostDraft(actor, id, input, key))); }
export function publishPost(db: SqlDatabase, actor: Actor, id: string, version: number, key: string, cookie?: string | null) { return withWorkSocialCommand(db,actor,{key,operation:'social.post.publish',type:'draft',id,purpose:'new-work',publishedDraftReplay:true},tx=>exposed(() => application(tx,undefined,undefined,cookie).publishPost(actor, id, version, key))); }
export function postComments(db: SqlDatabase, actor: StaffActor, id: string, cursor?: string) { return exposed(async() => application(db,await workSocialReadScope(db,actor)).postComments(actor, id, cursor)); }
async function presentPosts<T extends {id:string;purpose:string;audience_kind:string|null}>(db:SqlDatabase,actor:StaffActor,posts:T[]):Promise<Array<T&{purchase?:import("@erpx/collaboration-server/domain/social-presentation").SocialPurchase;handoverReceipt?:import("@erpx/operations-server/public/handover").HandoverAcknowledgement|null}>>{const ids=posts.filter(post=>post.purpose==='handover'&&post.audience_kind==='participants').map(post=>post.id),[view,receipts]=await Promise.all([workSocialPresentation(db,actor,posts.map(post=>post.id)),handoverAcknowledgements(db,actor,ids)]),byId=new Map(receipts.map(receipt=>[receipt.postId,receipt]));return posts.map(post=>({...post,...(ids.includes(post.id)?{handoverReceipt:byId.get(post.id)??null}:{}),...(view.posts?{purchase:view.posts[post.id]??{newWork:false,settleExisting:false,history:false,revision:'unavailable',createTask:false}}:{})}));}
export function socialPresentation(db:SqlDatabase,actor:StaffActor){return workSocialPresentation(db,actor);}
export function postViews(db: SqlDatabase, actor: StaffActor, ids: string[], commentLimit: number) { return exposed(async() => presentPosts(db,actor,await application(db,await workSocialReadScope(db,actor)).postViews(actor, ids, commentLimit))); }
export function postView(db: SqlDatabase, actor: StaffActor, id: string) { return exposed(async() => (await presentPosts(db,actor,[await application(db,await workSocialReadScope(db,actor)).postView(actor, id)]))[0]); }
export async function homePosts(db: SqlDatabase, actor: StaffActor, filter: {
    tag?: string;
    following?: boolean;
    branchId?: string;
    teamId?: string;
    before?: number;
    beforeId?: string;
    limit?: number;
    propertyId?: string;
    purpose?: PostPurpose;
    stream?: "conversations" | "milestones";
} = {}) {
  const purchase=await workSocialReadScope(db,actor),load = () => exposed(async() => presentPosts(db,actor,await application(db,purchase).homePosts(actor, filter)));
  // Original cache revisions predate Commercial source history. Enforced reads
  // execute their current statement gate rather than returning a stale private feed.
  if(purchase.prefix)return load();
  // Some semantic source readers pass only a StaffActor. They cannot share a workspace cache.
  if (!("holdingId" in actor) || !("scope" in actor) || !("modules" in actor)) return load();
  const selection = { tag: filter.tag ?? null, following: !!filter.following,
    branchId: filter.branchId ?? null, teamId: filter.teamId ?? null, before: filter.before ?? null,
    beforeId: filter.beforeId ?? "", limit: Math.max(1, Math.min(filter.limit ?? 20, 20)),
    propertyId: filter.propertyId ?? null, purpose: filter.purpose ?? null, stream: filter.stream ?? null };
  return cachedHomeRead(actor as Actor, db, "feed", selection, load,
    { complete: value => Array.isArray(value) && value.every(post => post.linkedSources.every(source => source.available)) });
}
export function postRevisionHistory(db: SqlDatabase, actor: StaffActor, id: string) { return exposed(async() => application(db,await workSocialReadScope(db,actor)).postRevisionHistory(actor, id)); }
export function postAction(db: SqlDatabase, actor: Actor, id: string, input: {
    action: "comment" | "delete_comment" | "edit_comment" | "appreciate" | "follow" | "report" | "hide" | "edit" | "retract";
    body?: string;
    content?: PostContent;
    expectedVersion?: number;
    active?: boolean;
    mentionUserIds?: string[];
    mentions?: Mention[];
    richContent?: unknown;
    parentCommentId?: string;
    commentId?: string;
    commentDraftId?: string;
    editDraftId?: string;
}, key: string, cookie?: string | null) { const purpose=input.action==='edit'||input.action==='edit_comment'||(input.action==='appreciate'||input.action==='follow')&&input.active?'new-work':input.action==='comment'?'settle-existing':'history';return withWorkSocialCommand(db,actor,{key,operation:`social.post.${input.action}`,type:'post',id,purpose},async tx=>exposed(() => workSocialReadScope(tx,actor).then(scope=>application(tx,scope,undefined,cookie).postAction(actor, id, input, key)))); }
export { postContentSchema, postDraftSchema } from '@erpx/collaboration-server/domain/social-home';
export type { PostContent } from '@erpx/collaboration-server/domain/social-home';
export type HomePost = Awaited<ReturnType<typeof postView>>;
