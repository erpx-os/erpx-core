import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import { ActiveAssignmentEvidenceRow, PendingAccessReviewEvidenceRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
import { executeNativeAll, executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
function identityAccessScope(actor: WorkContext) {
    if (actor.departmentId)
        return { values: [actor.branchId, actor.departmentId] };
    if (actor.branchId)
        return { values: [actor.branchId, actor.branchId] };
    return { values: [] as string[] };
}
export function executiveMainEvidenceSources(db: SqlDatabase) {
    return { async factsIdentityAccessUserNames(ids: string[]): Promise<Map<string, string>> {
            const control = (await runtimeEnv()).CONTROL_DB;
            try {
                const rows = (await executeNativeAll<{
                    id: string;
                    name: string;
                }>(control, await planIdentityControlRead('pc_user_id_name_json', [JSON.stringify(ids)]))).results;
                return new Map(rows.map((row) => [row.id, row.name]));
            }
            catch (error) {
                // The minimal integration control database does not install Better Auth's
                // user table. Production does; preserve all other database failures.
                if ((error as {
                    code?: string;
                })?.code === "42P01")
                    return new Map<string, string>();
                throw error;
            }
        }, async factsSearchActiveAssignmentEvidence(actor: WorkContext, cursor: {
            userId: string;
            role: string;
            createdAt: undefined;
            recordId: string;
        } | {
            userId: undefined;
            role: undefined;
            createdAt: number;
            recordId: string;
        } | null, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "active-assignments";
            cursor?: string | undefined;
        }, now: number): Promise<{
            rows: ActiveAssignmentEvidenceRow[];
        }> {
            const mode = actor.departmentId ? 2 : actor.branchId ? 1 : 0, scopeBranch = actor.branchId;
            const values = [actor.companyId, now, now, now, mode, mode, scopeBranch, scopeBranch, mode, scopeBranch, actor.departmentId,
                input.query || null, input.query || null,
                cursor?.userId ?? null, cursor?.userId ?? null, cursor?.userId ?? null, cursor?.role ?? null, cursor?.role ?? null, cursor?.recordId ?? null,
                input.limit + 1];
            const rows = (await executeNativeAll<ActiveAssignmentEvidenceRow>(db, await planIdentityControlRead('pc_exec_active_evidence_search', values))).results;
            return { rows };
        }, async factsReadActiveAssignmentEvidence(actor: WorkContext, now: number, id: string): Promise<{
            row: ActiveAssignmentEvidenceRow | null;
        }> {
            const scope = identityAccessScope(actor);
            const kind = actor.departmentId ? 'pc_exec_active_department' : actor.branchId ? 'pc_exec_active_branch' : 'pc_exec_active_holding';
            const row = await executeNativeFirst<ActiveAssignmentEvidenceRow>(db, await planIdentityControlRead(kind, [actor.companyId, now, now, now, ...scope.values, id]));
            return { row };
        }, async factsSearchPendingAccessReviewEvidence(actor: WorkContext, cursor: {
            userId: string;
            role: string;
            createdAt: undefined;
            recordId: string;
        } | {
            userId: undefined;
            role: undefined;
            createdAt: number;
            recordId: string;
        } | null, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "pending-access-reviews";
            cursor?: string | undefined;
        }): Promise<{
            rows: PendingAccessReviewEvidenceRow[];
        }> {
            const mode = actor.departmentId ? 2 : actor.branchId ? 1 : 0, scopeBranch = actor.branchId;
            const values = [actor.companyId, mode, mode, scopeBranch, scopeBranch, mode, scopeBranch, actor.departmentId,
                input.query || null, input.query || null,
                cursor?.createdAt ?? null, cursor?.createdAt ?? null, cursor?.createdAt ?? null, cursor?.recordId ?? null,
                input.limit + 1];
            const rows = (await executeNativeAll<PendingAccessReviewEvidenceRow>(db, await planIdentityControlRead('pc_exec_pending_evidence_search', values))).results;
            return { rows };
        }, async factsReadPendingAccessReviewEvidence(actor: WorkContext, id: string): Promise<{
            row: PendingAccessReviewEvidenceRow | null;
        }> {
            const scope = identityAccessScope(actor);
            const kind = actor.departmentId ? 'pc_exec_pending_department' : actor.branchId ? 'pc_exec_pending_branch' : 'pc_exec_pending_holding';
            const row = await executeNativeFirst<PendingAccessReviewEvidenceRow>(db, await planIdentityControlRead(kind, [actor.companyId, ...scope.values, id]));
            return { row };
        } };
}
