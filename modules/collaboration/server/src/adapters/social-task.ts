import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import {socialTaskOriginStatement} from "./native-social-task-origin";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import { aiSnapshotGuard } from '@erpx/agent-server/public/ai-providers';
import {readablePost,sourceSnapshot,sourceGuard} from '@erpx/collaboration-server/public/social-source';
import type { StaffActor } from '@erpx/operations-server/public/staff-policy';
import { createSocialTaskApplication } from '@erpx/collaboration-server/application/social-task';
import {nativeCollaborationGuard,nativeOwnerReadFirst} from './native-owner-read';
import type { TaskSource } from '@erpx/collaboration-server/domain/social-task';
export { taskSourceSchema } from '@erpx/collaboration-server/domain/social-task';
export async function taskSourceStatements(db: SqlDatabase, actor: StaffActor, key: string, taskId: string, users: string[], source?: TaskSource, projectId?: string | null) {
    const app = createSocialTaskApplication<SqlStatement>({ clock: { now: () => Date.now() }, repository: {
            taskOrigin: taskId => nativeOwnerReadFirst<{
                post_id: string;
            }>(db, 'system', 'social_task_origin_post_by_task', [taskId]),
            aiProvider: (id, user) => nativeOwnerReadFirst<{
                provider_json: string | null;
            }>(db, 'system', 'social_task_ai_provider', [id, user]),
            guardAiDraft: (key, id, user, post, hash, version, now) => nativeCollaborationGuard(db, 'system', 'social_task_ai_draft_guard', key, 'ai-draft', [id, user, post, hash, version, now]),
            bindTaskOrigin: (post, task, version, hash, draft, user, now) => socialTaskOriginStatement(db, actor as WorkContext, { key, post, task, version, hash, draft, user, now })
        }, sources: { read: (a, id) => readablePost(db, a, id), snapshot: (a, id, c) => sourceSnapshot(db, a, id, c), guard: (...args) => sourceGuard(db, ...args) }, providerGuard: (key, snapshot) => aiSnapshotGuard(db, key, snapshot) });
    try {
        return await app.taskSourceStatements(actor, key, taskId, users, source, projectId);
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
