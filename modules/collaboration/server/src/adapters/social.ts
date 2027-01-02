import 'server-only';
import { holdingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import {socialPostScope} from '@erpx/collaboration-server/public/social-source-policy';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { FeedFilter } from '@erpx/collaboration-server/domain/social';
import { createSocialApplication } from '@erpx/collaboration-server/application/social';
import {workSocialReadScope} from '@erpx/collaboration-server/public/work-social-read-policy';
import {nativeInboxSqlFragment} from './native-inbox-statements';
import {nativeOwnerReadAll} from './native-owner-read';
async function exposed<T>(action: () => Promise<T>) { try {
    return await action();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
async function scopeSql(context: WorkContext, alias = "p") {
    return socialPostScope(context, alias);
}
async function filterSql(companyId: string, filter: FeedFilter) {
    if (filter === "team")
        return nativeInboxSqlFragment(companyId, 'social_feed_filter_team');
    if (filter === "records")
        return nativeInboxSqlFragment(companyId, 'social_feed_filter_record');
    if (filter === "following")
        return nativeInboxSqlFragment(companyId, 'social_feed_filter_following');
    return "";
}
function application(db: SqlDatabase,purchase:Awaited<ReturnType<typeof workSocialReadScope>>={prefix:'',where:'TRUE',args:[],prefixKey:'pa:open:0',whereKey:'ws:open'}) {
    return createSocialApplication({ async feed(context, filter) {
            const scope = await scopeSql(context);
            const followingBindings = filter === "following" ? [context.userId, context.userId, context.userId] : [];
            const response = await nativeOwnerReadAll<Record<string, unknown>>(db,context.companyId,'social_feed',[...purchase.args,context.userId, context.userId, ...scope.bindings, ...followingBindings],{ctePrefix:purchase.prefixKey,runtimePredicate:`${purchase.whereKey}|scope:${context.departmentId?'department':'branch'}:${context.assignmentId?1:0}|filter:${filter==='records'?'record':filter==='all'?'':filter}`});
            const rows = response.results;
            const comments = await Promise.all(rows.map((row) => nativeOwnerReadAll<Record<string, unknown>>(db,context.companyId,'social_feed_comments_by_post',[row.id])));
            return { rows, comments };
        }, async stories(context) {
            const scope = await scopeSql(context, "social_stories");
            return nativeOwnerReadAll<Record<string, unknown>>(db,context.companyId,'social_stories',[...purchase.args,...scope.bindings],{ctePrefix:purchase.prefixKey,runtimePredicate:`${purchase.whereKey}|scope:${context.departmentId?'department':'branch'}:${context.assignmentId?1:0}`});
        } });
}
function listFeed(holdingId: string, context: WorkContext, filter: FeedFilter = "all") { return holdingResources(holdingId).then(async({ write: db }) => exposed(() => workSocialReadScope(db,context).then(scope=>application(db,scope).listFeed(holdingId, context, filter)))); }
export function listStories(holdingId: string, context: WorkContext) { return holdingResources(holdingId).then(async({ write: db }) => exposed(() => workSocialReadScope(db,context,true).then(scope=>application(db,scope).listStories(holdingId, context)))); }
export { createStorySchema } from '@erpx/collaboration-server/domain/social';
