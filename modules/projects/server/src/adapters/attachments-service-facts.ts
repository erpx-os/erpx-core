import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {nativeProjectGuard,nativeProjectWriteStatement} from './native-projects-read';
/** Closed Projects attachment target. The former generic table/column lists
 * only ever resolved to this single owner variant. */
const projectTarget = "project";
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (targetType !== projectTarget)
        return null;
    const companyId = actor.companyId;
    return nativeProjectGuard('projects_guard_attachment_project_version', commandId, `attachment-owner-${index}`, [targetId, companyId, version], db, companyId, { companyId: actor.companyId, userId: actor.userId, assignmentId: actor.assignmentId });
}
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number, companyId = '') {
    if (targetType !== projectTarget)
        return null;
    return nativeProjectWriteStatement(db, 'projects_write_attachment_version_step', [now, targetId, expectedVersion, companyId]);
}
export function attachmentServiceProjectsFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number, companyId = '') => ownerVersionStep(db, targetType, targetId, expectedVersion, now, companyId) };
}
