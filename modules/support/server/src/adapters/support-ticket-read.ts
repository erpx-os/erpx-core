
import 'server-only';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type {Row} from '@erpx/commerce-server/public/commerce';

import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

import { createGetSupportTicket, createSupportTicketSourceGuards } from "@erpx/support-server/application/support";

import{nativeSupportReadRuntime}from '@erpx/support-server/adapters/read-runtime';
import{nativeSupportGuard,nativeSupportLock,nativeSupportReadFirst}from '@erpx/support-server/adapters/native-support-read';
import{args}from '@erpx/support-server/adapters/support-ticket-read-sources';
import type{SourceRecordReadServices}from '@erpx/records-server/public/source-record-contract';
/** Bind order only: the assignment-access predicate SQL is owned by the
 * native read registry (`support_rd_ticket_by_id` et al.); no SQL text is
 * composed or returned here. */
export function supportTicketReadPredicate(a: WorkContext) {
    return { bindings: [a.assignmentId, a.userId, a.role] };
}
export function createNativeSupportTicketRead(sources:SourceRecordReadServices<WorkContext,SqlDatabase,SqlStatement>){const{read:readSourceRecord,visible:visibleSourceRecord,guards:sourceRecordGuards}=sources;
async function sourceVisible(a: WorkContext, row: Row, provided?:SqlDatabase):Promise<boolean> { if (!row.source_record_json)
    return true; const input = JSON.parse(String(row.source_record_json)); return Boolean(await visibleSourceRecord(a, { kind: input.kind, id: input.id },provided)); }
async function supportTicketSourceGuards(db: SqlDatabase, a: WorkContext, key: string, id: string, version: number, step: string):Promise<SqlStatement[]> { const mutation = await createSupportTicketSourceGuards({ ticket: (actor,id)=>getSupportTicket(actor,id,db), current: async (a, id, version, key, step) => { const access = supportTicketReadPredicate(a); return { native: [...await nativeSupportLock('support_lock_ticket_source_row', [id, a.companyId], db), await nativeSupportGuard('support_gd_ticket_version_access', key, step, [id, version, a.companyId, ...access.bindings], db)] }; }, source: async (a, input) => readSourceRecord(a, input, db), origin: async (a, key, source, step) => ({ native: await sourceRecordGuards(db, a, key, source, step) }), combine: (current, origin) => ({ native: [...current.native as SqlStatement[], ...origin.native as SqlStatement[]] }) })(a, key, id, version, step); return mutation.native as SqlStatement[]; }
async function getSupportTicket(a: WorkContext, id: string, provided?:SqlDatabase):Promise<Row> { const runtime = nativeSupportReadRuntime(a,provided); await runtime.requirePurchase("support.tickets"); return createGetSupportTicket({ ...runtime, ticket: async (a, id) => { const write = await runtime.database(); return nativeSupportReadFirst<Row>('support_rd_ticket_by_id', [id, ...args(a), ...supportTicketReadPredicate(a).bindings], write); }, sourceVisible:(a,row)=>sourceVisible(a,row,provided) })(a, id); }
return{getSupportTicket,supportTicketSourceGuards,sourceVisible};}
