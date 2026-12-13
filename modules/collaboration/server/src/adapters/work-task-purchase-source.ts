import 'server-only';
import {workOperationsSettlementSources} from '@erpx/operations-server/public/work-package-obligation-sources';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {workSocialNativePostPredicate} from '@erpx/collaboration-server/adapters/work-social-source';
import {nativeInboxSqlFragment} from './native-inbox-statements';
import {nativeCollaborationLock,COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES,COLLABORATION_LOCK_WORK_TASK_SOCIAL_AUDIENCE} from './native-collaboration-lock';
import {nativeOwnerReadFirst} from './native-owner-read';
export function workTaskSocialSourceLocks(database:SqlDatabase){return nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES);}
/** Original team audience membership is a source of private conversation
 * authority. Its lease must precede a consumer's first Holding snapshot. */
export function workTaskSocialAudienceSourceLocks(database:SqlDatabase){return nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_AUDIENCE);}
/** A linked-module label never licenses freeform social content. Native
 * non-system posts require Work Social unless actual PMS/Project source FKs
 * prove their included owner. Unknown lineage stays conservative. Resolve
 * native Company + persisted task
 * origin, and return only a private source witness to its command owner. */
export async function workTaskSocialPurchaseSource(database:SqlDatabase,companyId:string,taskId:string,requestedPostId?:string){
 const row=await nativeOwnerReadFirst<{work_social:boolean;posts_image:string;origin_image:string}>(database,companyId,'work_task_social_purchase_source',[taskId,requestedPostId??null,requestedPostId??null,companyId]);
 return {workSocial:row?.work_social??false,postsImage:row?.posts_image??'',originImage:row?.origin_image??''};
}

/** Fixed native task alias for the owner list statement, before LIMIT. */
async function workTaskSocialPurchasePredicate(){return (await nativeInboxSqlFragment('system','work_task_social_purchase_predicate_head'))+(await workSocialNativePostPredicate('post'))+')';}

/** Closed existing-task source facts for private evidence consumers. Origins
 * without a live same-Company post remain in the witness rather than silently
 * disappearing. This is never a client authority snapshot. */
export async function workTaskSocialFileSourceRows(){const originExists=await nativeInboxSqlFragment('system','social_task_origin_post_exists'),revisionsAgg=await nativeInboxSqlFragment('system','work_task_social_file_revisions_agg'),head=await nativeInboxSqlFragment('system','work_task_social_file_rows_head'),workSocial=await nativeInboxSqlFragment('system','work_task_social_file_rows_work_social'),originsAgg=await nativeInboxSqlFragment('system','work_task_social_file_origins_agg'),postsHead=await nativeInboxSqlFragment('system','work_task_social_file_posts_agg_head'),postsClose=await nativeInboxSqlFragment('system','work_task_social_file_posts_agg_close'),commentsHead=await nativeInboxSqlFragment('system','work_task_social_file_comments_agg_head'),commentsClose=await nativeInboxSqlFragment('system','work_task_social_file_comments_agg_close'),sourcesHead=await nativeInboxSqlFragment('system','work_task_social_file_sources_agg_head'),sourcesClose=await nativeInboxSqlFragment('system','work_task_social_file_sources_agg_close'),rowsClose=await nativeInboxSqlFragment('system','work_task_social_file_rows_close'),fromClose=await nativeInboxSqlFragment('system','work_task_social_file_rows_from_close');return head+(await workTaskSocialPurchasePredicate())+workSocial+originsAgg+postsHead+originExists+postsClose+commentsHead+originExists+commentsClose+sourcesHead+originExists+sourcesClose+revisionsAgg+rowsClose+workOperationsSettlementSources.tasks+fromClose;}
