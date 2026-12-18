import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import type { StaffActor } from '@erpx/operations-server/public/staff-policy';

import type { PostRow } from '@erpx/collaboration-server/domain/social-source';

import { createSocialSourceApplication, type SocialSourceRepository } from '@erpx/collaboration-server/application/social-source';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';

import {workSocialReadScope} from '@erpx/collaboration-server/public/work-social-read-policy';
import {nativeCollaborationGuard,nativeOwnerReadAll,nativeOwnerReadFirst} from './native-owner-read';

function application(db: SqlDatabase,purchase:Awaited<ReturnType<typeof workSocialReadScope>>={prefix:'',where:'TRUE',args:[],prefixKey:'pa:open:0',whereKey:'ws:open'}) {
    const repository: SocialSourceRepository<SqlStatement> = { async publishedPost(id: string, companyId: string, userId: string, now: number, now2: number, value: string[]) {
            return nativeOwnerReadFirst<PostRow>(db, companyId, value.length ? 'social_source_published_post_with_assignment' : 'social_source_published_post', [...purchase.args, id, companyId, userId, now, now2, ...value], undefined, { ctePrefix: purchase.prefixKey, runtimePredicate: purchase.whereKey });
        },
        guardPublishedSource(key: string, step: string, id: string, company_id: string, version: number, user: string, now: number, now2: number) {
            return nativeCollaborationGuard(db, 'system', 'social_source_published_guard', key, step, [id, company_id, version, user, now, now2]);
        },
        async selectedComments(id: string, ids: string[]) {
            return nativeOwnerReadAll<{
                id: string;
                body: string;
                author_name: string;
                version: number;
            }>(db, 'system', 'social_source_selected_comments', [id, JSON.stringify(ids)]);
        } };
    return createSocialSourceApplication({ repository, clock: { now: () => Date.now() }, sha256 });
}
async function exposed<Result>(work: () => Promise<Result>) {
    try {
        return await work();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function readablePost(db: SqlDatabase, actor: Pick<StaffActor, "userId" | "companyId"> & Partial<Pick<StaffActor, "assignmentId">>, id: string) { return exposed(async() => application(db,await workSocialReadScope(db,actor)).readablePost(actor, id)); }
export function sourceGuard(db: SqlDatabase, key: string, post: PostRow, user: string, step: string) { return application(db).sourceGuard(key, post, user, step); }
export async function sourceSnapshot(db: SqlDatabase, actor: Pick<StaffActor, "userId" | "companyId">, id: string, commentIds: string[]) { return exposed(async() => application(db,await workSocialReadScope(db,actor)).sourceSnapshot(actor, id, commentIds)); }
