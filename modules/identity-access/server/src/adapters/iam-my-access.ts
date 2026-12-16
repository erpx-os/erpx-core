import 'server-only';
import { activeHoldingBindings, holdingResources, runtimeEnv, type HoldingId } from '../../../../../platform/runtime/server/src/public/runtime';
import { iamRole } from '@erpx/identity-access-server/public/iam-store';
import { createOwnIamAccess } from '@erpx/identity-access-server/application/my-access';
import { planIdentityStatement } from './native-control-read-plan';
export async function ownIamAccess(userId: string) {
    const databases = new Map<string, Awaited<ReturnType<typeof holdingResources>>["write"]>();
    const database = async (holdingId: string | null) => { const key = holdingId ?? 'platform'; let db = databases.get(key); if (!db) {
        db = holdingId ? (await holdingResources(holdingId as HoldingId)).write : (await runtimeEnv()).CONTROL_DB;
        databases.set(key, db);
    } return db; };
    return createOwnIamAccess({ holdings: activeHoldingBindings, now: Date.now, assignments: async (holdingId, userId, now) => {
            const db = await database(holdingId);
            return (await planIdentityStatement(db, 'pc_my_access_assignments', [now, userId])
                .all<Record<string, unknown>>()).results;
        }, platformAssignments: async (userId, now) => {
            const db = await database(null);
            return (await planIdentityStatement(db, 'pc_platform_self_assignments', [now, userId])
                .all<Record<string, unknown>>()).results;
        }, role: async (holdingId, companyId, id) => iamRole(await database(holdingId), companyId, id) })(userId);
}
