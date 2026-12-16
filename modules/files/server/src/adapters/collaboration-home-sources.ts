import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeFilesGuard, nativeFilesReadAll, nativeWrite } from './native-files-command';
export function collaborationHomeSources(db: SqlDatabase) {
    return { revokeUnusedDraftFiles(now: number, recordId: string, keptAttachmentIds: string[]) {
            return nativeWrite('SF_REVOKE_DRAFT', [now, recordId, JSON.stringify(keptAttachmentIds)]);
        }, expireUnusedDraftUploads(now: number, recordId: string) {
            return nativeWrite('SF_EXPIRE_DRAFT_UPLOADS', [now, recordId]);
        }, async publishImages(ids: string[], id: string, companyId: string) {
            return nativeFilesReadAll<{ id: string }>('RD_FILES_SOCIAL_PUBLISH_IMAGES', [JSON.stringify(ids), id, companyId], db).then(result => result);
        }, guardPublishImage(key: string, value: string, attachmentId: string | null, id: string, companyId: string) {
            return nativeFilesGuard('files_guard_social_publish_image', key, value, [attachmentId, id, companyId]);
        }, guardNoPendingUploads(key: string, value: "uploads", id: string, now: number) {
            return nativeFilesGuard('files_guard_social_no_pending_uploads', key, value, [id, now]);
        }, async images(allowed: string[], allowed2: string[]) {
            return nativeFilesReadAll<{ post_id: string; id: string; original_name: string; media_type: string }>('RD_FILES_SOCIAL_IMAGES', [JSON.stringify(allowed), JSON.stringify(allowed2)], db);
        }, async legacyImages(id: string, companyId: string) {
            return nativeFilesReadAll<{ id: string }>('RD_FILES_SOCIAL_LEGACY_IMAGES', [id, companyId], db);
        }, async retainedImages(value: (string | null)[], id: string, id2: string, companyId: string) {
            return nativeFilesReadAll<{ id: string }>('RD_FILES_SOCIAL_RETAINED_IMAGES', [JSON.stringify(value), id, id2, companyId], db);
        }, async uploadedImages(value: (string | null)[], editDraftId: string | undefined, userId: string, companyId: string, id: string, version: number) {
            return nativeFilesReadAll<{ id: string }>('RD_FILES_SOCIAL_UPLOADED_IMAGES', [JSON.stringify(value), editDraftId, userId, companyId, id, version], db);
        }, guardRetainedImage(key: string, value: string, attachmentId: string | null, id: string, id2: string, companyId: string) {
            return nativeFilesGuard('files_guard_social_retained_image', key, value, [attachmentId, id, id2, companyId]);
        }, guardUploadedImage(key: string, value: string, attachmentId: string | null, value2: string, userId: string, companyId: string, id: string, version: number) {
            return nativeFilesGuard('files_guard_social_uploaded_image', key, value, [attachmentId, value2, userId, companyId, id, version]);
        }, revokeUnusedPostFiles(now: number, id: string, id2: string, value: (string | null)[]) {
            return nativeWrite('SF_REVOKE_POST', [now, id, id2, JSON.stringify(value.filter((entry): entry is string => typeof entry === 'string' && entry.length > 0))]);
        }, expireUnusedPostUploads(now: number, id: string, id2: string) {
            return nativeWrite('SF_EXPIRE_POST_UPLOADS', [now, id, id2]);
        }, async commentImages(value: (string | null)[], commentDraftId: string, companyId: string) {
            return nativeFilesReadAll<{ id: string }>('RD_FILES_SOCIAL_COMMENT_IMAGES', [JSON.stringify(value), commentDraftId, companyId], db);
        }, guardCommentImage(key: string, value: string, attachmentId: string | null, commentDraftId: string, companyId: string) { return nativeFilesGuard('files_guard_social_comment_image', key, value, [attachmentId, commentDraftId, companyId]); }, revokeUnusedCommentFiles(now: number, commentDraftId: string, value: (string | null)[]) {
            return nativeWrite('SF_REVOKE_COMMENT', [now, commentDraftId, JSON.stringify(value.filter((entry): entry is string => typeof entry === 'string' && entry.length > 0))]);
        } };
}
