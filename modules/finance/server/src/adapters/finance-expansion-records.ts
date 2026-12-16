import { withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import 'server-only';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {nativeFinanceReadAll,nativeFinanceReadFirst} from "./native-finance-read";
import {financeCompanyTools} from "@erpx/finance-server/public/finance-company-tools";
import {instrumentWorkspace} from "@erpx/finance-server/public/finance-instruments";
import {assetPolicyWorkspace} from "@erpx/finance-server/public/finance-asset-policies";
import {createFinanceExpansionRecords} from "@erpx/finance-server/application/expansion-records";
import type {FinanceExpansionKind,FinanceRecordRow as Row} from "@erpx/finance-server/domain/record-kinds";
export {isFinanceExpansionKind,type FinanceExpansionKind} from "@erpx/finance-server/domain/record-kinds";
export async function financeExpansionRecord(actor:WorkContext,kind:FinanceExpansionKind,id:string){
 return withFinancePurchasedRead(actor,async database=>{
 let write:SqlDatabase;
 return createFinanceExpansionRecords({error:(...args)=>new ApiError(...args),permission:requirePermission,ready:async actor=>{write=database??(await holdingResources(actor.holdingId)).write},
 row:async(actor,kind,id)=>kind==="finance_instrument"?nativeFinanceReadFirst<Row>('finance_rd_expansion_instrument_row',[actor.companyId,id],write):kind==="finance_instrument_run"?nativeFinanceReadFirst<Row>('finance_rd_expansion_instrument_run_row',[actor.companyId,id],write):kind==="finance_asset_policy"?nativeFinanceReadFirst<Row>('finance_rd_expansion_asset_policy_row',[actor.companyId,id],write):nativeFinanceReadFirst<Row>('finance_rd_expansion_asset_policy_run_row',[actor.companyId,id],write),
 tools:financeCompanyTools,instrumentWorkspace,assetPolicyWorkspace,
 instrumentEdition:async(actor,id)=>nativeFinanceReadFirst<Row>('finance_rd_instrument_edition',[actor.companyId,id],write),
 instrumentRuns:async(actor,id)=>(await nativeFinanceReadAll<Row>('finance_rd_instrument_runs',[actor.companyId,id],write)).results,
 assetPolicy:async(actor,id)=>nativeFinanceReadFirst<Row>('finance_rd_asset_policy_row',[actor.companyId,id],write),
 assetPolicyRuns:async(actor,id)=>(await nativeFinanceReadAll<Row>('finance_rd_asset_policy_runs',[actor.companyId,id],write)).results
 }).financeExpansionRecord(actor,kind,id);
 },kind==="finance_instrument"||kind==="finance_instrument_run"?"finance.advanced":"finance.accounting");
}
