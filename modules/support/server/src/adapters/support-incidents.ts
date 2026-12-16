import{supportIncidentReadPredicate}from '@erpx/support-server/public/support-incident-read';
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type {Row} from '@erpx/commerce-server/public/commerce';
import { nativeSupportRuntime } from "@erpx/support-server/adapters/command-runtime";
import { nativeSupportReadAll } from "@erpx/support-server/adapters/native-support-read";
import { createIncidentWork } from "@erpx/support-server/application/support-incidents";
const args = (a: WorkContext) => [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];

export async function incidentWork(a: WorkContext) { const runtime = nativeSupportRuntime(a), access = await runtime.purchase("support.incidents"); if (!access.history) return []; const items = await createIncidentWork({ incidents: async (a) => { const write = await runtime.database(), permission = supportIncidentReadPredicate(a); return (await nativeSupportReadAll<Row>("support_rd_incident_work", [a.userId, ...args(a), ...permission.bindings], write)).results; } })(a); return items.map(item => ({ ...item, canAct: item.canAct && access.settleExisting, queue: item.queue === "todo" && !access.settleExisting ? "waiting" as const : item.queue })); }
