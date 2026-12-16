
import 'server-only';

import type { StaffActor } from '@erpx/operations-server/public/staff-policy';

import { type PostDraft } from '@erpx/collaboration-server/domain/social-home';

import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

import { readablePost } from '@erpx/collaboration-server/public/social-source';

import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { ApiError } from '@erpx/platform-runtime-server/public/http';




import {requireWorkSocialDraftRead} from '@erpx/collaboration-server/adapters/work-social-draft-policy';
import {nativeOwnerReadFirst} from './native-owner-read';
import{createSocialUploadRead,type createSocialUploadReadPorts}from '@erpx/collaboration-server/application/social-home';

export function nativeSocialUploadReadRepository(db:SqlDatabase):createSocialUploadReadPorts<SqlStatement>['repository']{return{async draft(id: string, companyId: string) {
            return nativeOwnerReadFirst<PostDraft>(db, companyId, 'social_upload_draft', [id, companyId]);
        },async publishedComment(published_comment_id: string, comment_parent_post_id: string) { return nativeOwnerReadFirst(db, 'system', 'social_upload_published_comment', [published_comment_id, comment_parent_post_id]); }};}
function application(db:SqlDatabase){return createSocialUploadRead({repository:{draft:(...args)=>nativeSocialUploadReadRepository(db).draft(...args),publishedComment:(...args)=>nativeSocialUploadReadRepository(db).publishedComment(...args)},readablePost: (...args) => inward(() => readablePost(db, ...args))});}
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
export async function socialUploadOwner(db: SqlDatabase, actor: StaffActor, id: string, edit = false) { const result=await exposed(() => application(db).socialUploadOwner(actor, id, edit));await requireWorkSocialDraftRead(db,actor,id,edit);return result; }
