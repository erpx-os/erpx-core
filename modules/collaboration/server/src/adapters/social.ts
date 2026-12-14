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
async function filterSql(companyId: string, filter: FeedFilter, topicExists: string = "", followFragments: readonly [string, string] = ["", ""]) {
    if (filter === "team")
        return nativeInboxSqlFragment(companyId, 'social_feed_filter_team');
    if (filter === "records")
        return nativeInboxSqlFragment(companyId, 'social_feed_filter_record');
    if (filter === "following") {
        const [head, or, topicHead] = await Promise.all([
            nativeInboxSqlFragment(companyId, 'social_feed_filter_following_head'),
            nativeInboxSqlFragment(companyId, 'social_feed_filter_following_or'),
            nativeInboxSqlFragment(companyId, 'social_feed_filter_following_topic_head'),
        ]);
        return `${head}${followFragments[0]}${or}${followFragments[1]}${topicHead}${topicExists}`;
    }
    return "";
}
function application(db: SqlDatabase,purchase:Awaited<ReturnType<typeof workSocialReadScope>>={prefix:'',where:'TRUE',args:[]}) {
    return createSocialApplication({ async feed(context, filter) {
            const scope = await scopeSql(context);
            const followingBindings = filter === "following" ? [context.userId, context.userId, context.userId] : [];
            const topicExists = filter === "following" ? await nativeInboxSqlFragment(context.companyId, 'social_following_topic_exists') : "";
            const followFragments: readonly [string, string] = filter === "following" ? [await nativeInboxSqlFragment(context.companyId, 'social_following_post_exists'), await nativeInboxSqlFragment(context.companyId, 'social_following_person_exists')] : ["", ""];
            const response = await nativeOwnerReadAll<Record<string, unknown>>(db,context.companyId,'social_feed',[...purchase.args,context.userId, context.userId, ...scope.bindings, ...followingBindings],{ctePrefix:purchase.prefix,runtimePredicate:`${scope.sql}${await filterSql(context.companyId, filter, topicExists, followFragments)} AND ${purchase.where}`});
            const rows = response.results;
            const comments = await Promise.all(rows.map((row) => nativeOwnerReadAll<Record<string, unknown>>(db,context.companyId,'social_feed_comments_by_post',[row.id])));
            return { rows, comments };
        }, async stories(context) {
            const scope = await scopeSql(context, "social_stories");
            return nativeOwnerReadAll<Record<string, unknown>>(db,context.companyId,'social_stories',[...purchase.args,...scope.bindings],{ctePrefix:purchase.prefix,runtimePredicate:`${scope.sql} AND ${purchase.where}`});
        } });
}
function listFeed(holdingId: string, context: WorkContext, filter: FeedFilter = "all") { return holdingResources(holdingId).then(async({ write: db }) => exposed(() => workSocialReadScope(db,context).then(scope=>application(db,scope).listFeed(holdingId, context, filter)))); }
export function listStories(holdingId: string, context: WorkContext) { return holdingResources(holdingId).then(async({ write: db }) => exposed(() => workSocialReadScope(db,context,true).then(scope=>application(db,scope).listStories(holdingId, context)))); }
export { createStorySchema } from '@erpx/collaboration-server/domain/social';
