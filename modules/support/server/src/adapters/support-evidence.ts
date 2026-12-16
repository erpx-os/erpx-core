import "server-only";
import { readSourceRecord, visibleSourceRecord, sourceRecordGuards } from "@erpx/records-server/public/source-record-policy";
import { nativeSupportReadFirst, nativeSupportGuard } from "@erpx/support-server/adapters/native-support-read";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeSupportReadRuntime } from "@erpx/support-server/adapters/read-runtime";
import { createNativeSupportTicketRead } from "@erpx/support-server/public/support-ticket-read";
import { createSupportEvidenceGuard } from "@erpx/support-server/application/support-evidence";
const nativeTicketRead = createNativeSupportTicketRead({ read: readSourceRecord, visible: visibleSourceRecord, guards: sourceRecordGuards });
const eligible = async (runtime: { database: () => Promise<SqlDatabase> }, a: WorkContext, id: string) => Boolean(await nativeSupportReadFirst('support_rd_evidence_eligibility', [id, a.userId], await runtime.database()));

/**
 * Read-only Support case policy for Files-side staging. The native Support
 * evidence command remains the only binder/revoker; this guard lets the Files
 * policy reject a ticket whose status, version, ownership or current
 * employment no longer permits evidence changes before any draft is written.
 */
export async function supportEvidenceGuard(db: SqlDatabase, a: WorkContext, id: string, expectedVersion: number, key: string) {
    const runtime = nativeSupportReadRuntime(a, db);
    const guard = createSupportEvidenceGuard({
        ...runtime,
        ticket: nativeTicketRead.getSupportTicket,
        eligible: async (a, id) => eligible(runtime, a, id),
        guard: async (a, id, expectedVersion, key, manager) => { const write = await runtime.database(); return { native: [await nativeSupportGuard(manager ? 'support_gd_evidence_manager' : 'support_gd_evidence_owner', key, 'support-evidence', [id, a.companyId, expectedVersion, a.branchId, a.branchId, a.departmentId, a.departmentId, a.userId], write)] }; },
    });
    return guard(a, id, expectedVersion, key);
}
