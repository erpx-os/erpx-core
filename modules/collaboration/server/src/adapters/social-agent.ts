import {withWorkSocialAiPhase,withWorkSocialQueueClaim,withWorkSocialQueueMaintenance,withWorkSocialCommand} from '@erpx/collaboration-server/adapters/work-social-purchases';
import { socialReplyEngineeringLock } from '@erpx/platform-administration-server/public/collaboration-reply-rollout';
import { socialReplyCompanyGuard } from '@erpx/organization-server/public/collaboration-reply-rollout';
import 'server-only';
import type { AiEndpoint as NativeAiEndpoint } from '@erpx/agent-server/public/ai-transport';
import sharp from 'sharp';
import type { StaffActor } from '@erpx/operations-server/public/staff-policy';
import type { BetaEnvironment } from '@erpx/manage-erpx-server/public/beta-config';
import type { SqlDatabase, SqlStatement, FileStore } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { socialAgentAssignmentGuard } from '@erpx/identity-access-server/public/collaboration-agent-authority';
import { captureJobAuthority, requireJobAuthority } from '@erpx/identity-access-server/public/iam-jobs';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import {readablePost,sourceSnapshot,sourceGuard} from '@erpx/collaboration-server/public/social-source';
import { nativeCollaborationCommit } from '@erpx/collaboration-server/adapters/native-command-commit';
import { resolveAiProvider, aiSnapshotGuard, aiUsageStatement } from '@erpx/agent-server/public/ai-providers';
import { generateProviderJson, withAiGatewayScope } from '@erpx/agent-server/public/ai-transport';
import { assertProductionModuleEnabled, productionFeatureGuard, scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import { aiRequestQuotaLock } from '@erpx/agent-server/public/ai-quota';
import { collaborationAgentSources as filesFacts } from '@erpx/files-server/public/collaboration-agent-sources';
import { collaborationAgentSources as agent } from '@erpx/agent-server/public/collaboration-agent-sources';
import { collaborationAgentSources as workflow } from '@erpx/workflow-server/public/collaboration-agent-sources';
import type { Reply } from '@erpx/collaboration-server/domain/social-agent';
import { createSocialAgentApplication, type SocialAgentRepository } from '@erpx/collaboration-server/application/social-agent';
import { nativeOwnerWriteSystemUnscoped } from '@erpx/collaboration-server/adapters/native-owner-write';
import { nativeSystemNotificationStatement } from './native-system-notification';
import { nativeCollaborationGuard, nativeOwnerReadFirst } from './native-owner-read';
import { COLLABORATION_LOCK_SOCIAL_QUOTA, nativeCollaborationLock } from './native-collaboration-lock';
/** Owner-planned read: no SQL text from the caller, executed on its own unit. */
const ownerRead = (db: SqlDatabase, companyId: string, kind: string, values: unknown[]) =>
    nativeSystemNotificationStatement(db, companyId,
        { userId: '', recordType: '', recordId: '', recordVersion: 0, message: '', kind, values_json: JSON.stringify(values) }, '', 0);
const scheduledReply = (company: string) => `(${scheduledFeaturePredicate(company, "collaboration")} AND ${scheduledFeaturePredicate(company, "agent")})`;
const replyFeatureGuards = (db: SqlDatabase, key: string, company: string) => process.env.NODE_ENV !== "production" ? [] : [
    socialReplyEngineeringLock(db, company),
    ...productionFeatureGuard(db, key, company, "agent"),
    socialReplyCompanyGuard(db, key, company),
];
async function inward<T>(action: () => Promise<T>) { try {
    return await action();
}
catch (error) {
    if (error instanceof ApiError)
        throw new BusinessRuleError(error.status, error.code, error.message);
    throw error;
} }
async function exposed<T>(action: () => Promise<T>) { try {
    return await action();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
function application(db: SqlDatabase, files?: FileStore) { const owner=db;
const write = (kind: string, values: unknown[], key: string, predicate?: string, now = Date.now()) =>
    nativeOwnerWriteSystemUnscoped(db, kind, values, key, now, predicate ? { predicate } : undefined);
const repository: SocialAgentRepository<SqlStatement> = { async requestReply(id: string, companyId: string, userId: string) { return nativeOwnerReadFirst<Reply>(db, companyId, 'social_agent_reply_read', [id, companyId, userId]); }, async triggerComment(owner_id: string, post_id: string) { return nativeOwnerReadFirst<Record<string, unknown>>(db, 'system', 'social_agent_comment_identity', [owner_id, post_id]); }, guardFailedReply(key: string, value: "failed", id: string) { return nativeCollaborationGuard(db, 'system', 'social_agent_failed_reply_guard', key, value, [id]); }, prepareRetry(value: string, now: number, id: string) { return write('agent_retry_prepare', [value, now, id], `agent-retry:${id}`, undefined, now); }, async expireLeases(now: number, now2: number) { return withWorkSocialQueueMaintenance(owner,now,()=>write('agent_lease_expire', [now, now2], `agent-expire:${now}`, scheduledReply('r.company_id'), now)); }, async claimReply(value: string, value2: number, now: number, value3: string | null, value4: string | null) { return withWorkSocialQueueClaim(owner,{token:value,leaseUntil:value2,now,postId:value3},()=>write('agent_reply_claim', [value,value2,now,value3,value4], `agent-claim:${value}`, scheduledReply('pending.company_id'), now).then(statement=>statement.first<Reply>())); }, async recentComments(post_id: string, now: number) { return (await ownerRead(db, 'system', 'social_agent_recent_comments', [post_id, now])).all<{
        id: string;
    }>(); }, async postContent(post_id: string, companyId: string) { return (await ownerRead(db, companyId, 'social_agent_post_content', [post_id, companyId])).first<{
        content_json: string | null;
    }>(); }, async commentContent(owner_id: string, post_id: string) { return nativeOwnerReadFirst<{
        rich_content_json: string | null;
    }>(db, 'system', 'social_agent_comment_content', [owner_id, post_id]); }, async lockSocialQuota(value: string) { return nativeCollaborationLock(db,'system',COLLABORATION_LOCK_SOCIAL_QUOTA,[value]); }, prepareReplyDraft(usageId: string, post_id: string, userId: string, version: number, hash: string, value: string, value2: string, value3: string, now: number, value4: number, value5: string | null) { return write('agent_reply_draft', [usageId, post_id, userId, version, hash, value, value2, value3, now, value4, value5], `agent-draft:${usageId}`, undefined, now); }, reserveUsage(usageId: string, companyId: string, userId: string, value: string, value2: number, now: number) { return write('agent_usage_reserve', [usageId, companyId, userId, value, value2, now], `agent-usage:${usageId}`, undefined, now); }, async currentParent(owner_id: string, post_id: string) { return nativeOwnerReadFirst<{
        id: string;
    }>(db, 'system', 'social_agent_comment_identity', [owner_id, post_id]); }, guardCurrentLease(usageId: string, value: "lease", id: string, lease_token: string, finish: number) { return nativeCollaborationGuard(db, 'system', 'social_agent_current_lease_guard', usageId, value, [id, lease_token, finish]); }, prepareReplyComment(value: string, post_id: string, ASSISTANT_ID: "erpx-assistant", aiName: string, body: string, value2: string, usageId: string, finish: number, finish2: number, value3: string | null) { return write('agent_reply_comment', [value, post_id, ASSISTANT_ID, aiName, body, value2, usageId, finish, finish2, value3], `agent-comment:${value}`); }, finishReply(finish: number, id: string) { return write('agent_reply_finish', [finish, id], `agent-finish:${id}`, undefined, finish); }, finishDraft(value: string, usageId: string) { return write('agent_draft_finish', [value, usageId], `agent-draft-finish:${usageId}`); }, finishUsage(inputTokens: number, outputTokens: number, usageId: string) { return write('agent_usage_finish', [inputTokens, outputTokens, usageId], `agent-usage-finish:${usageId}`); }, failReply(explanation: string, code: string, now: number, id: string, lease_token: string,actorJson:string,ownerType:"post"|"comment",ownerId:string) { return write('agent_reply_fail', [explanation, code, now, id, lease_token,actorJson,ownerType,ownerId], `agent-fail:${id}`, undefined, now); }, failDraft(usageId: string) { return write('agent_draft_fail', [usageId], `agent-draft-fail:${usageId}`); }, failUsage(usageId: string) { return write('agent_usage_fail', [usageId], `agent-usage-fail:${usageId}`); }, legacyPostImages:(...args)=>filesFacts(db).legacyPostImages(...args),imageSource:(...args)=>filesFacts(db).imageSource(...args),quotaAllowed:(...args)=>agent(db).quotaAllowed(...args),guardQuota:(...args)=>agent(db).guardQuota(...args),assistantName:(...args)=>agent(db).assistantName(...args),clearReserveAssertions:(...args)=>workflow(db).clearReserveAssertions(...args),clearFinishAssertions:(...args)=>workflow(db).clearFinishAssertions(...args),clearFailureAssertions:(...args)=>workflow(db).clearFailureAssertions(...args) }; return createSocialAgentApplication<SqlStatement>({ repository, clock: { now: () => Date.now() }, identifiers: { next: () => crypto.randomUUID() }, production: process.env.NODE_ENV === 'production', fileAvailable: Boolean(files), sha256, batch: effects => db.batch(effects),writePhase:(actor,phase,prepare)=>inward(()=>withWorkSocialAiPhase(owner,actor,phase,async transaction=>{const previous=db;db=transaction;try{return await transaction.batch(await prepare());}finally{db=previous;}})), readImagePhase:(actor,phase,read)=>inward(()=>withWorkSocialAiPhase(owner,actor,phase,async transaction=>{const previous=db;db=transaction;try{return await read();}finally{db=previous;}})),readObject: async (key) => { const object = await files?.get(key); return object ? object.arrayBuffer() : null; }, resizeImage: async (bytes) => 'data:image/jpeg;base64,' + (await sharp(Buffer.from(bytes)).resize(1200, 1200, { fit: 'inside', withoutEnlargement: true }).jpeg({ quality: 80 }).toBuffer()).toString('base64'), reportFailure: facts => console.warn(JSON.stringify(facts)), replyFeatureGuards: (...args) => replyFeatureGuards(db, ...args), assignmentGuard: (...args) => socialAgentAssignmentGuard(db, ...args), captureJobAuthority: (...args) => inward(() => captureJobAuthority(db, ...args)), requireJobAuthority, iamMutationGuards: (...args) => iamMutationGuards(db, ...args), readablePost: (...args) => inward(() => readablePost(db, ...args)), sourceSnapshot: (...args) => inward(() => sourceSnapshot(db, ...args)), sourceGuard: (...args) => sourceGuard(db, ...args), resolveAiProvider: (...args) => inward(() => resolveAiProvider(db, ...args)), aiSnapshotGuard: (...args) => aiSnapshotGuard(db, ...args), aiUsageStatement: (...args) => aiUsageStatement(db, ...args), generateProviderJson: (endpoint, messages, tokens) => inward(() => generateProviderJson(endpoint as NativeAiEndpoint, messages, tokens)), withAiGatewayScope: (endpoint, ...args) => withAiGatewayScope(endpoint as NativeAiEndpoint, ...args), assertProductionModuleEnabled: (...args) => inward(() => assertProductionModuleEnabled(db, ...args)), aiRequestQuotaLock: (...args) => aiRequestQuotaLock(db, ...args), commands: { commit: (...args) => inward(() => nativeCollaborationCommit(db, ...args)) } }); }
export function retryAgentReply(db: SqlDatabase, actor: StaffActor, id: string, key: string) { return exposed(async()=>{const row=await nativeOwnerReadFirst<{post_id:string}>(db,actor.companyId,'social_agent_reply_post',[id,actor.companyId,actor.userId]);if(!row)throw new ApiError(404,'REPLY_UNAVAILABLE','This assistant request is unavailable.');return withWorkSocialCommand(db,actor,{key,operation:'social.agent.retry',type:'post',id:row.post_id,purpose:'settle-existing'},transaction=>application(transaction).retryAgentReply(actor,id,key));}); }
export function drainSocialAgent(db: SqlDatabase, env: BetaEnvironment, postId?: string, provider = generateProviderJson, files?: FileStore, holdingId?: string) { return exposed(() => application(db, files).drainSocialAgent(env, postId, (endpoint, messages, tokens) => inward(() => provider(endpoint as NativeAiEndpoint, messages, tokens)), holdingId, provider === generateProviderJson)); }
