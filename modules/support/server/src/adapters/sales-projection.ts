import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {Row} from '@erpx/commerce-server/public/commerce';
import {supportWorkspacePurchaseAccess} from '@erpx/support-server/public/support';
import { nativeSupportReadAll } from '@erpx/support-server/adapters/native-support-read';

/** Order-scope and ticket-actor policy values stay scalar binds; the scope,
 * Commerce order projection and source predicates are fixed owner SQL in the
 * native read registry. No TypeScript SQL or customer content is emitted. */
const scopeBinds = (actor: WorkContext): unknown[] => [
  actor.companyId,
  actor.branchId,
  actor.branchId,
  actor.departmentId,
  actor.departmentId,
];
const policyBinds = (actor: WorkContext): unknown[] => [actor.assignmentId, actor.userId, actor.role];

export async function salesSupportCounts(write:SqlDatabase,actor:WorkContext,ids:string[]){
  if (!(await supportWorkspacePurchaseAccess(actor, write)).history) return [];
  return (await nativeSupportReadAll<{ customer_id: string; count: number }>(
    'support_rd_sales_support_counts',
    [...scopeBinds(actor), ...scopeBinds(actor), ...policyBinds(actor), JSON.stringify(ids)],
    write,
  )).results;
}

export async function salesOpenSupportCases(write:SqlDatabase,actor:WorkContext,id:string){
  if (!(await supportWorkspacePurchaseAccess(actor, write)).history) return [];
  return (await nativeSupportReadAll<Row>(
    'support_rd_sales_open_support_cases',
    [...scopeBinds(actor), ...scopeBinds(actor), ...policyBinds(actor), id],
    write,
  )).results;
}
