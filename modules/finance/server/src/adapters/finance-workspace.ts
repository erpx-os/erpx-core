import "server-only";
import { requireFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";

import { hasPermission } from "@erpx/platform-contracts/permissions";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import {calculateCloseReconciliations} from '@erpx/finance-server/public/finance';
import { intercompanyWorkspace } from "@erpx/finance-server/public/finance-intercompany";
import { consolidationRunWorkspace } from "@erpx/finance-server/public/finance-consolidation";
import {financeExpansionClosePending} from "@erpx/finance-server/public/native-expansion-close";
import { readListPage } from "@erpx/work-projection-server/public/list-page";
import {financeSetupAuthority} from "@erpx/finance-server/public/finance-starter";

import {createFinanceWorkspace} from '@erpx/finance-server/application/workspace';
import type {PaymentRecord,CountRow,ClosePeriodSource,CloseReadiness,PaymentObligationFilters} from '@erpx/finance-server/domain/workspace';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {financeWorkspacePeoplePayments} from '@erpx/people-payroll-server/public/finance-workspace-sources';
import {headers as nextHeaders} from 'next/headers';
import {nativePeriodCloseWorkspace} from '@erpx/finance-ui/public/server';
import {nativeSetupCounts, type SetupCounts} from './native-lane-3/setup-client';
import {nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceReadScalarFirst} from './native-finance-read';
export type {FinanceAttention,PaymentObligation,PaymentObligationFilters,ClosePeriodRow} from '@erpx/finance-server/domain/workspace';
const readinessUnavailable=(status=503,code='NATIVE_FINANCE_PERIOD_CLOSE_UNAVAILABLE'):never=>{throw new ApiError(status,code,'The native Finance period-close readiness is unavailable.');};
/** Exact native readiness projection. The native owner computes the count; a
 * missing, malformed or denied reply closes the read without a TS SQL fallback. */
export async function periodCloseReadiness(reply:Response|undefined):Promise<CloseReadiness>{
  if(!reply||reply.status!==200||!reply.body){void reply?.body?.cancel().catch(()=>undefined);return readinessUnavailable(reply?.status && reply.status>=400&&reply.status<600?reply.status:503);}
  let value:unknown;
  try{value=await reply.json();}catch{return readinessUnavailable(502,'NATIVE_FINANCE_PERIOD_CLOSE_INVALID');}
  const count=(value as {data?:{readiness?:{openManufacturing?:unknown}}})?.data?.readiness?.openManufacturing;
  if(typeof count!=='number'||!Number.isSafeInteger(count)||count<0)return readinessUnavailable(502,'NATIVE_FINANCE_PERIOD_CLOSE_INVALID');
  return {openManufacturing:count};
}
/** Company Finance period-close readiness read through the owner's native
 * workspace transport. The current browser headers carry the session context. */
export async function nativePeriodCloseReadiness(actor:WorkContext,periodId:string):Promise<CloseReadiness>{
  if(!periodId||periodId.includes('/')||periodId.includes('\\'))return readinessUnavailable(422,'NATIVE_FINANCE_PERIOD_CLOSE_INVALID');
  const reply=await nativePeriodCloseWorkspace(new Request('http://native-period-close.invalid',{headers:new Headers(await nextHeaders() as unknown as Headers)}),actor as Parameters<typeof nativePeriodCloseWorkspace>[1],actor.holdingSlug,periodId);
  return periodCloseReadiness(reply);
}
function nativeFinanceWorkspace(provided?:SqlDatabase){let write:SqlDatabase;
  const setup = new Map<string, Promise<SetupCounts>>();
  const setupFacts = (actor: WorkContext) => {
    const key = `${actor.holdingId}\u0000${actor.companyId}`;
    let pending = setup.get(key);
    if (!pending) { pending = nativeSetupCounts(actor); setup.set(key, pending); }
    return pending;
  };
  return createFinanceWorkspace({error:(...args)=>new ApiError(...args),permission:requirePermission,hasPermission,ready:async actor=>{write=provided??(await holdingResources(actor.holdingId)).write;await requireFinancePurchasedRead(write,actor)},today:()=>new Date().toISOString().slice(0,10),businessDate:()=>new Intl.DateTimeFormat('en-CA',{timeZone:'Asia/Bangkok',year:'numeric',month:'2-digit',day:'2-digit'}).format(new Date()),reconciliation:(actor,period)=>calculateCloseReconciliations(write,actor,period),expansionPending:(actor,start,end)=>financeExpansionClosePending(write,actor.companyId,start,end),closeReadiness:(actor,periodId)=>nativePeriodCloseReadiness(actor,periodId),consolidation:consolidationRunWorkspace,intercompany:intercompanyWorkspace,setupAuthority:actor=>financeSetupAuthority(write,actor.companyId),paymentRecords:async(actor,query)=>{  const clauses = ["p.company_id=?"], args: unknown[] = [actor.companyId];
  const search = query.search;
  if (search) { clauses.push("(p.payment_number ILIKE ? OR COALESCE(f.name,'') ILIKE ?)"); args.push(`%${search}%`,`%${search}%`); }
  if (query.status) { clauses.push("p.status=?"); args.push(query.status); }
  return readListPage<PaymentRecord>(write, {
    sql: `SELECT p.id,p.payment_number,p.kind,p.payment_date,p.currency,p.amount_minor,p.outstanding_minor,p.status,f.name AS party_name,
      CAST(p.payment_date AS text)||':'||p.payment_number AS page_key FROM finance_payments p LEFT JOIN finance_parties f ON f.id=p.party_id
      WHERE ${clauses.join(" AND ")}`,
    args, scope: [actor.holdingId,actor.companyId,"finance-payment-records",search,query.status], cursor: query.cursor, limit:query.limit, descending: true,
  });
},peoplePayments:actor=>financeWorkspacePeoplePayments(write,actor.companyId,actor),workbenchCounters:async(actor,today)=>nativeFinanceReadFirst<CountRow>('finance_rd_workspace_workbench_counters',[actor.companyId,today,actor.companyId,today,actor.companyId,today,actor.companyId,today,actor.companyId,actor.companyId,actor.companyId,actor.companyId,actor.companyId,actor.companyId,actor.companyId,actor.companyId,actor.companyId,today],write),
firstCurrency:async(actor)=>{const currency=(await setupFacts(actor)).firstCurrency;return currency===null?null:{base_currency:currency};},
dueAmounts:async(actor,today)=>(await nativeFinanceReadAll<{kind:string;currency:string;amount_minor:number}>('finance_rd_workspace_due_amounts',[actor.companyId,today,today],write)).results,
genericPayments:async(actor)=>(await nativeFinanceReadAll<Record<string,string|number|null>>('finance_rd_workspace_generic_payments',[actor.companyId],write)).results,
supplierBatches:async(actor)=>(await nativeFinanceReadAll<Record<string,string|number|null>>('finance_rd_workspace_supplier_batches',[actor.companyId],write)).results,
refunds:async(actor)=>(await nativeFinanceReadAll<Record<string,string|number|null>>('finance_rd_workspace_refunds',[actor.companyId],write)).results,
periods:async(actor)=>(await nativeFinanceReadAll<ClosePeriodSource>('finance_rd_workspace_periods',[actor.companyId],write)).results,
pendingTax:async(actor,endDate)=>nativeFinanceReadScalarFirst<number>('finance_rd_workspace_pending_vat',[endDate,actor.companyId],write,"value"),
charts:async(actor)=>(await nativeFinanceReadAll<Record<string, string | number | null>>('finance_rd_workspace_chart_list',[actor.companyId],write)).results,
accountCount:async(actor)=>({count:(await setupFacts(actor)).accountCount}),
periodCount:async(actor)=>({count:(await setupFacts(actor)).periodCount}),
taxCount:async(actor)=>({count:(await setupFacts(actor)).taxCount}),
bankCount:async(actor)=>({count:(await setupFacts(actor)).bankCount}),
parties:async(actor)=>(await nativeFinanceReadAll<Record<string, string | number | null>>('finance_rd_workspace_parties',[actor.companyId],write)).results,
profileCount:async(actor,businessDate)=>nativeFinanceReadFirst<{count:number}>('finance_rd_workspace_profile_count',[actor.companyId,businessDate],write),
controlCount:async(actor)=>nativeFinanceReadFirst<{count:number}>('finance_rd_workspace_control_count',[actor.companyId],write)});}
export const paymentRecordsWorkspace=(actor:WorkContext,query:{q?:string;paymentStatus?:string;paymentCursor?:string},limit=30,provided?:SqlDatabase)=>nativeFinanceWorkspace(provided).paymentRecordsWorkspace(actor,query,limit);
export const financeWorkbench=(actor:WorkContext,asOf?:string,provided?:SqlDatabase)=>nativeFinanceWorkspace(provided).financeWorkbench(actor,asOf);
export const paymentObligationsWorkspace=(actor:WorkContext,filters:PaymentObligationFilters={},provided?:SqlDatabase)=>nativeFinanceWorkspace(provided).paymentObligationsWorkspace(actor,filters);
export const closeWorkspace=(actor:WorkContext,provided?:SqlDatabase)=>nativeFinanceWorkspace(provided).closeWorkspace(actor);
export const groupFinanceWorkspace=async(actor:WorkContext)=>{const write=(await holdingResources(actor.holdingId)).write;await requireFinancePurchasedRead(write,actor);return nativeFinanceWorkspace().groupFinanceWorkspace(actor);};
export const financeSetupWorkspace=(actor:WorkContext,provided?:SqlDatabase)=>nativeFinanceWorkspace(provided).financeSetupWorkspace(actor);
