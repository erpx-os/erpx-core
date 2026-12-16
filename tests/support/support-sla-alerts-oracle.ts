/**
 * TEST ORACLE — lane 314 de-exported `supportAlerts` from the TS support
 * adapter (definition retained intra-file for `getSupportAlert` /
 * `supportAlertWork`). Integration suites still assert its live behavior;
 * this copy is the adapter function verbatim (minus `server-only`).
 */
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { nativeSupportRuntime } from "@erpx/support-server/adapters/command-runtime";
import { nativeSupportReadAll } from "@erpx/support-server/adapters/native-support-read";
import { createSupportAlerts } from "@erpx/support-server/application/support-sla-alerts";
import type { SupportAlert as Alert } from "@erpx/support-server/domain/support-sla-alerts";

export async function supportAlerts(a: WorkContext): Promise<Alert[]> {
    const runtime = nativeSupportRuntime(a), access = await runtime.requirePurchase("support.sla");
    const rows = await createSupportAlerts({ ...runtime, alerts: async (a) => {
            const write = await runtime.database();
            return (await nativeSupportReadAll<Alert>('support_rd_sla_alerts', [a.userId, a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId], write)).results;
        } })(a); return rows.map(row => ({ ...row, can_ack: access.settleExisting ? row.can_ack : 0 }));
}
