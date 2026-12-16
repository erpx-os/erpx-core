import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from '@erpx/commerce-server/public/commerce';

import { createGetSupportIncident } from "@erpx/support-server/application/support-incidents";
import{nativeSupportReadRuntime}from '@erpx/support-server/adapters/read-runtime';
import{nativeSupportReadFirst}from '@erpx/support-server/adapters/native-support-read';
const args = (a: WorkContext) => [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];
/** Bind order only: the assignment-access predicate SQL is owned by the
 * native read registry (`support_rd_incident_by_id` et al.); no SQL text is
 * composed or returned here. */
export function supportIncidentReadPredicate(a: WorkContext) {
    return { bindings: [a.assignmentId, a.userId, a.role] };
}
export async function getSupportIncident(a: WorkContext, id: string, provided?:SqlDatabase) {
    const runtime = nativeSupportReadRuntime(a,provided);
    await runtime.requirePurchase("support.incidents");
    return createGetSupportIncident({ ...runtime, incident: async (a, id) => {
            const write = await runtime.database();
            return nativeSupportReadFirst<Row>('support_rd_incident_by_id', [a.userId, id, ...args(a), ...supportIncidentReadPredicate(a).bindings], write);
        } })(a, id);
}
