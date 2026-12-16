import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import {financeCommandReceipts} from "@erpx/workflow-server/public/finance-command-receipts";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";
import { nativeFinanceReadAll, nativeFinanceReadFirst, nativeFinanceReadScalarFirst, nativeFinanceGuard } from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
import type { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { isTransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { samePerson } from "@erpx/platform-contracts/iam";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { financeReviewSchema } from "@erpx/finance-server/public/finance-books";
import { requireFinanceTool } from "@erpx/finance-server/public/finance-company-tools";
import { requireFinanceMoneyScale } from "@erpx/finance-server/public/finance-money-policy";
import {createFinancePlanning,type PlanningRepository} from '@erpx/finance-server/application/planning';
import type {PlanRow,PlanAccount as Account,LedgerLine,budgetEditionSchema,forecastEditionSchema,financialReportSchema} from '@erpx/finance-server/domain/planning';
export {budgetEditionSchema,forecastEditionSchema,financialReportSchema} from '@erpx/finance-server/domain/planning';
function nativePlanningRepository(db:SqlDatabase):PlanningRepository{const write=db;return {moneyScale:(companyId,currency)=>requireFinanceMoneyScale(db,companyId,currency),tool:companyId=>requireFinanceTool(db,companyId,'planning'),replay:<T>(actor:WorkContext,key:string,op:string,id:string,input:unknown)=>replayCommand<T>(db,actor,key,op,id,input),book:async(actor,chart)=>nativeFinanceReadFirst<{base_currency:string}>('finance_rd_active_chart_base_currency',[chart, actor.companyId],db),
accounts:async(actor,chart)=>(await nativeFinanceReadAll<Account>('finance_rd_plan_accounts', [chart, actor.companyId], db)).results,
dimension:async(actor,code,value)=>nativeFinanceReadFirst('finance_rd_plan_dimension', [actor.companyId, code, value], db),
commandReplay:async<Result>(actor:WorkContext,key:string,op:string,input:unknown)=>{  const receipt = await financeCommandReceipts(write).record(key);
  if (receipt) {
    const prior = await replayCommand<Result>(
      write,
      actor,
      key,
      op,
      receipt.record_id,
      input,
    );
    if (prior) return prior;
  }
return null;},
parent:async(actor,parentId,chartId,kind)=>nativeFinanceReadFirst<PlanRow>('finance_rd_plan_edition_parent',[parentId, actor.companyId, chartId, kind],write),
saveCommit:async(facts)=>{const {actor,kind,base,content,key,op,input,edition,id,hash,now}=facts;const guards=[];if(base.parentId){    guards.push(
      nativeFinanceGuard('finance_guard_plan_edition_approved_version',key,"parent",[base.parentId, actor.companyId, base.expectedVersion!]),
    );}return nativeFinanceCommit(write, actor, key, op, input, id, 1, { id, version: 1, status: "draft", edition, contentHash: hash }, 'collab_plan_edition_create', [id, actor.companyId, base.chartId, kind, base.name, base.parentId ?? null, edition, JSON.stringify(content), hash, actor.userId, now], guards);},
bankAccount:async(actor,id)=>nativeFinanceReadFirst('finance_rd_plan_bank_account', [id, actor.companyId], write),
decisionRow:async(actor,id)=>nativeFinanceReadFirst<PlanRow>('finance_rd_plan_edition_point',[id, actor.companyId],write),
decisionCommit:async(facts)=>{const {actor,id,input,action,key,op,row,now}=facts;const status=action === "approve" ? "approved" : "rejected";return nativeFinanceCommit(write, actor, key, op, input, id, row.version + 1, { id, status, version: row.version + 1 }, 'collab_plan_edition_review', [status, actor.userId, input.reason, now, id], [
      nativeFinanceGuard('finance_guard_plan_edition_draft_version',key,"version",[id, actor.companyId, input.expectedVersion]),
    ]);},
editions:async(actor,chartId)=>(await nativeFinanceReadAll<Record<string, unknown>>('finance_rd_plan_editions', [actor.companyId, chartId], write)).results,
snapshots:async(actor,chartId)=>(await nativeFinanceReadAll<Record<string, unknown>>('finance_rd_plan_snapshots', [actor.companyId, chartId], write)).results,
plan:async(actor,id,kind)=>nativeFinanceReadFirst<PlanRow>('finance_rd_plan_edition_approved_point',[id, actor.companyId, kind],db),
actual:async(actor,chartId,accountId,month,dims)=>nativeFinanceReadScalarFirst<number>('finance_rd_plan_actual', [actor.companyId, chartId, accountId, month, dims], write, 'value'),
category:async(accountId)=>nativeFinanceReadFirst<{ category: string }>('finance_rd_plan_category', [accountId], write),
ledger:async(actor,chartId,endDate)=>(await nativeFinanceReadAll<LedgerLine>('finance_rd_plan_ledger', [actor.companyId, chartId, endDate], db)).results,
lockChart:async(chartId)=>nativeFinanceLockEffect('finance_lock_advisory_xact_hashed',[`finance-book-${chartId}`],db).run(),
snapshotCommit:async(facts)=>{const {actor,id,input,key,op,row,snapshotId,result,sourceHash,csv,exportHash,now}=facts;return nativeFinanceCommit(db, actor, key, op, input, id, row.version, result, 'collab_plan_snapshot', [snapshotId, actor.companyId, id, input.startDate, input.endDate, JSON.stringify(result), sourceHash, actor.userId, now, csv, exportHash]);},
exportRow:async(actor,id)=>nativeFinanceReadFirst<{result_json:string;export_content:string|null;export_sha256:string|null}>('finance_rd_plan_export_row', [id, actor.companyId], write),
recordRow:async(actor,id)=>nativeFinanceReadFirst<PlanRow>('finance_rd_plan_edition_point',[id,actor.companyId],write),
budgetSources:async(actor,chartId,accountId,month,dims,page)=>(await nativeFinanceReadAll<Record<string, unknown>>('finance_rd_plan_budget_source', [actor.companyId,chartId,accountId,month,dims,(page-1)*30], write)).results,
sourceSnapshot:async(actor,id)=>nativeFinanceReadFirst<{result_json:string;content_json:string;source_hash:string;chart_id:string;start_date:string;end_date:string}>('finance_rd_plan_source_snapshot', [id, actor.companyId, actor.companyId], write),
sourceJournals:async(actor,selected)=>(await nativeFinanceReadAll<Record<string, unknown>>('finance_rd_plan_source_journals',[actor.companyId,selected.join(',')],write)).results}}
function nativePlanning(provided?:SqlDatabase,owned=false){const database=async(actor:WorkContext)=>provided??(await holdingResources(actor.holdingId)).write;return createFinancePlanning({error:(...args)=>new ApiError(...args),permission:requirePermission,samePerson,now:Date.now,id:()=>crypto.randomUUID(),hash:sha256,read:async actor=>nativePlanningRepository(await database(actor)),transaction:async(actor,run)=>owned?run(nativePlanningRepository(await database(actor))):financeTransaction(await database(actor),db=>run(nativePlanningRepository(db))),snapshotTransaction:async(actor,run)=>{const write=await database(actor);if(owned)return run(nativePlanningRepository(write));if(!isTransactionalSqlDatabase(write))throw new ApiError(503,'TRANSACTION_REQUIRED','Report snapshots require PostgreSQL.');return financeTransaction(write,db=>run(nativePlanningRepository(db)))}})}
export const prepareBudgetEdition=(actor: WorkContext,input: z.input<typeof budgetEditionSchema>,key: string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.budget.prepare",purpose:"new-work"},tx=>nativePlanning(tx,Boolean(tx)).prepareBudgetEdition(actor,input,key));
export const importBudgetCsv=(actor: WorkContext,input: {
    chartId: string;
    name: string;
    year: number;
    csv: string;
    parentId?: string;
    expectedVersion?: number;
  },key: string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.budget.prepare",purpose:"new-work"},tx=>nativePlanning(tx,Boolean(tx)).importBudgetCsv(actor,input,key));
export const prepareForecastEdition=(actor: WorkContext,input: z.input<typeof forecastEditionSchema>,key: string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.forecast.prepare",purpose:"new-work"},tx=>nativePlanning(tx,Boolean(tx)).prepareForecastEdition(actor,input,key));
export const prepareFinancialReport=(actor: WorkContext,input: z.input<typeof financialReportSchema>,key: string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.report.prepare",purpose:"new-work"},tx=>nativePlanning(tx,Boolean(tx)).prepareFinancialReport(actor,input,key));
export const decideFinancePlan=(actor: WorkContext,id: string,input: z.infer<typeof financeReviewSchema>,action: "approve" | "reject",key: string)=>withFinancePurchasedCommand(actor,{key,operation:`finance.plan.${action}`,purpose:"settle-existing"},tx=>nativePlanning(tx,Boolean(tx)).decideFinancePlan(actor,id,input,action,key));
export const financePlanningWorkspace=(actor: WorkContext,chartId: string)=>withFinancePurchasedRead(actor,db=>nativePlanning(db).financePlanningWorkspace(actor,chartId));
export const budgetActuals=(actor: WorkContext,id: string)=>withFinancePurchasedRead(actor,db=>nativePlanning(db).budgetActuals(actor,id));
export const snapshotFinancialReport=(actor: WorkContext,id: string,input: { startDate: string; endDate: string },key: string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.report.snapshot",purpose:"settle-existing"},tx=>nativePlanning(tx,Boolean(tx)).snapshotFinancialReport(actor,id,input,key));
export const exportFinancialReport=(actor:WorkContext,id:string)=>withFinancePurchasedRead(actor,db=>nativePlanning(db).exportFinancialReport(actor,id));
export const financePlanRecord=(actor:WorkContext,id:string)=>withFinancePurchasedRead(actor,db=>nativePlanning(db).financePlanRecord(actor,id));
export const budgetSourceRecords=(actor:WorkContext,id:string,index:number,page=1)=>withFinancePurchasedRead(actor,db=>nativePlanning(db).budgetSourceRecords(actor,id,index,page));
export const financialReportSourceRecords=(actor:WorkContext,id:string,args:Record<string,string>,page=1)=>withFinancePurchasedRead(actor,db=>nativePlanning(db).financialReportSourceRecords(actor,id,args,page));
