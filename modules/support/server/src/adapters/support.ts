import{nativeSupportReadAll}from '@erpx/support-server/adapters/native-support-read';
import{createNativeSupportTicketRead,supportTicketReadPredicate}from '@erpx/support-server/public/support-ticket-read';
import{args}from '@erpx/support-server/adapters/support-ticket-read-sources';
import 'server-only';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type {Row} from '@erpx/commerce-server/public/commerce';

import { readSourceRecord, visibleSourceRecord, sourceRecordGuards } from "@erpx/records-server/public/source-record-policy";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeSupportRuntime } from "@erpx/support-server/adapters/command-runtime";
import { createSupportWork, createSupportRecipients } from "@erpx/support-server/application/support";

/** Purchase metadata only; callers retain their own authority and record gates. */
export function supportWorkspacePurchaseAccess(a: WorkContext, provided?: SqlDatabase) { return nativeSupportRuntime(a, provided).purchase("support.tickets"); }
async function supportTicketRecipients(a: WorkContext, ticketId: string) { const runtime = nativeSupportRuntime(a); await runtime.requirePurchase("support.tickets", "settle-existing"); return createSupportRecipients({ ...runtime, recipients: async (a, ticketId) => { const write = await runtime.database(); return (await nativeSupportReadAll<{ id: string; name: string }>("support_rd_ticket_recipients", [ticketId, a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId], write)).results; } })(a, ticketId); }
/** Internal incident adapter shares the native ticket recipient reader; no separate order lookup remains. */
export { supportTicketRecipients as supportRecipients };
export async function supportWork(a: WorkContext) { const runtime = nativeSupportRuntime(a), access = await runtime.purchase("support.tickets"); if (!access.history) return []; const items = await createSupportWork({ tickets: async (a) => { const write = await runtime.database(); return (await nativeSupportReadAll<Row>("support_rd_ticket_work", [...args(a), ...supportTicketReadPredicate(a).bindings], write)).results; }, sourceVisible })(a); return items.map(item => ({ ...item, canAct: item.canAct && access.settleExisting, queue: item.queue === "todo" && !access.settleExisting ? "waiting" as const : item.queue })); }

const{getSupportTicket,sourceVisible}=createNativeSupportTicketRead({read:readSourceRecord,visible:visibleSourceRecord,guards:sourceRecordGuards});
export{getSupportTicket};
