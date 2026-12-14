import {withFinancePurchasedCommand,withFinancePurchasedRead,requireFinancePurchasedRead} from "@erpx/finance-server/adapters/purchase-boundary";
import {nativeFinanceReadFirst,nativeFinanceReadAll,nativeFinanceReadScalarFirst,nativeFinanceGuard,nativeFinanceReadStatement} from './native-finance-read';
import {financeCommandReceipts} from "@erpx/workflow-server/public/finance-command-receipts";
import type { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { samePerson } from "@erpx/platform-contracts/iam";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import type {financeReviewSchema} from "@erpx/finance-server/domain/review";
import { requireFinanceTool } from "@erpx/finance-server/public/finance-company-tools";
import { readListPage } from "@erpx/work-projection-server/public/list-page";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {createFinanceCollections} from '@erpx/finance-server/application/collections';
import type {CollectionInvoice,CollectionQuery,collectionCaseSchema,reviseCollectionCaseSchema} from '@erpx/finance-server/domain/collections';
export {collectionCaseSchema,reviseCollectionCaseSchema} from '@erpx/finance-server/domain/collections';
export type {CollectionQuery} from '@erpx/finance-server/domain/collections';
function nativeCollections(provided?:SqlDatabase){let write:SqlDatabase;return createFinanceCollections({error:(...args)=>new ApiError(...args),permission:requirePermission,samePerson,ready:async actor=>{write=provided??(await holdingResources(actor.holdingId)).write},now:Date.now,id:()=>crypto.randomUUID(),hash:sha256,tool:actor=>requireFinanceTool(write,actor.companyId,'collections'),replay:async(actor,key,op,input)=>{const r=await financeCommandReceipts(write).record(key);return r?replayCommand(write,actor,key,op,r.record_id,input):null},reviewReplay:(actor,key,op,id,input)=>replayCommand(write,actor,key,op,id,input),invoice:async(actor,id)=>nativeFinanceReadFirst<CollectionInvoice>('finance_rd_collection_invoice_row',[id,actor.companyId],write),
existingStage:async(actor,row,ageStage)=>nativeFinanceReadFirst('finance_rd_collection_existing_stage',[actor.companyId,row.id,row.version,ageStage],write),
prepareCommit:async(facts)=>{const {actor,key,op,input,id,row,ageStage,message,hash}=facts;return nativeFinanceCommit(write, actor, key, op, input, id, 1, { id, status: "draft", version: 1, message, stage: ageStage }, 'collab_finance_collection_prepare', [id, actor.companyId, row.id, row.version, input.asOf, ageStage, row.outstanding_minor, row.currency, message, hash, actor.userId, Date.now(), id], [
      nativeFinanceGuard('finance_guard_collections_tool',key,"tool",[actor.companyId]),
      nativeFinanceGuard('finance_guard_collection_invoice_prepare',key,"invoice",[row.id,actor.companyId,row.version,row.outstanding_minor,row.party_version]),
    ]);},
parent:async(actor,parentId)=>nativeFinanceReadFirst<{
      id: string;
      root_id: string;
      revision_number: number;
      version: number;
      invoice_id: string;
      stage: string;
      status: string;
      as_of_date: string;
    }>('finance_rd_collection_case_by_id',[parentId, actor.companyId],write),
hasChild:async(parentId)=>nativeFinanceReadFirst('finance_rd_collection_case_child',[parentId],write),
hasDelivery:async(rootId)=>nativeFinanceReadFirst('finance_rd_collection_case_delivery',[rootId],write),
reviseCommit:async(facts)=>{const {actor,key,op,parentId,input,id,parent,invoice,message,sourceHash,now}=facts;return nativeFinanceCommit(write, actor, key, op, { parentId, ...input }, id, 1, {
      id,
      rootId: parent.root_id,
      parentId,
      revision: parent.revision_number + 1,
      version: 1,
      status: "draft",
      message,
      stage: parent.stage,
    }, 'collab_finance_collection_revise', [parentId, id, actor.companyId, invoice.id, invoice.version, input.asOf, parent.stage, invoice.outstanding_minor, invoice.currency, message, sourceHash, actor.userId, now, parent.root_id, parent.revision_number + 1, parentId, parent.version + 1, input.reason], [
      nativeFinanceGuard('finance_guard_collections_tool',key,"tool",[actor.companyId]),
      nativeFinanceGuard('finance_guard_collection_revise_parent',key,"parent",[parentId,actor.companyId,input.expectedVersion,parent.status,parentId,parent.root_id]),
      nativeFinanceGuard('finance_guard_collection_invoice_revise',key,"invoice",[invoice.id,actor.companyId,invoice.version,invoice.outstanding_minor,invoice.status,invoice.party_version]),
    ]);},
case:async(actor,id)=>nativeFinanceReadFirst<{
      status: string;
      version: number;
      invoice_id: string;
      invoice_version: number;
      source_hash: string;
      message: string;
      prepared_by: string;
      reviewed_by: string | null;
    }>('finance_rd_collection_case_by_id',[id, actor.companyId],write),
decisionCommit:async(facts)=>{const {actor,id,input,action,key,op,row,invoice,status,now,payloadHash}=facts;
  const effects = [];
  if (action !== "cancel") effects.push(nativeFinanceGuard('finance_guard_collection_invoice_decide',key,"invoice",[invoice!.id,actor.companyId,invoice!.version,invoice!.outstanding_minor,invoice!.status,invoice!.party_version]));
  effects.push(nativeFinanceGuard('finance_guard_collection_case_version',key,"case-version",[id,actor.companyId,input.expectedVersion,row.status]));
  const deliver = action === "test-deliver";
  return nativeFinanceCommit(write, actor, key, op, input, id, row.version + 1, { id, status, version: row.version + 1, adapter: deliver ? "test" : null }, deliver ? 'collab_finance_collection_deliver' : 'collab_finance_collection_decide', deliver ? [id, actor.companyId, actor.userId, payloadHash, now, status, status, actor.userId, status, input.reason, status, now, id] : [status, status, actor.userId, status, input.reason, status, now, id], effects);},
picker:async(actor,asOf,query,search)=>{  const [invoicePlan, casePlan] = await Promise.all([
    nativeFinanceReadStatement('finance_rd_collection_invoices_paged', [actor.companyId, asOf, search, search]),
    nativeFinanceReadStatement('finance_rd_collection_cases_paged', [actor.companyId, search, search]),
  ]);
  const [invoices, cases] = await Promise.all([
    readListPage<Record<string, unknown> & { id: string; page_key: string }>(
      write,
      {
        sql: invoicePlan.sql,
        args: [...invoicePlan.values],
        cursor: query.invoiceCursor,
        scope: [actor.companyId, "finance-collection-invoices", asOf, search],
      },
    ),
    readListPage<Record<string, unknown> & { id: string; page_key: string }>(
      write,
      {
        sql: casePlan.sql,
        args: [...casePlan.values],
        cursor: query.caseCursor,
        descending: true,
        scope: [actor.companyId, "finance-collection-cases", search],
      },
    ),
  ]);
return {invoices,cases};},
chart:async(actor,chartId)=>nativeFinanceReadFirst<{ base_currency: string }>('finance_rd_fin5_chart_currency',[chartId,actor.companyId],write),
bookSource:async(actor,chartId,asOf)=>nativeFinanceReadFirst<{ primary_chart_id: string }>('finance_rd_collection_book_source',[actor.companyId,chartId,asOf],write),
exposures:async(actor,asOf,chartId)=>(await nativeFinanceReadAll<{id:string;kind:string;due_date:string;currency:string;historical_outstanding_minor:number;historical_base_outstanding_minor:number}>('finance_rd_collection_exposures',[actor.companyId,asOf,chartId],write)).results,
opening:async(actor,chartId,asOf)=>nativeFinanceReadScalarFirst<string|number>('finance_rd_collection_bank_opening',[actor.companyId,chartId,asOf],write,'value')});}
export const prepareCollectionCase=(actor:WorkContext,input:z.infer<typeof collectionCaseSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.collection.prepare",purpose:"settle-existing",capability:"finance.receivables"},tx=>nativeCollections(tx).prepareCollectionCase(actor,input,key));
export const reviseCollectionCase=(actor:WorkContext,parentId:string,input:z.infer<typeof reviseCollectionCaseSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.collection.revise",purpose:"settle-existing",capability:"finance.receivables"},tx=>nativeCollections(tx).reviseCollectionCase(actor,parentId,input,key));
export const decideCollectionCase=(actor:WorkContext,id:string,input:z.infer<typeof financeReviewSchema>,action:'approve'|'cancel'|'test-deliver',key:string)=>withFinancePurchasedCommand(actor,{key,operation:`finance.collection.${action}`,purpose:"settle-existing",capability:"finance.receivables"},tx=>nativeCollections(tx).decideCollectionCase(actor,id,input,action,key));
export const collectionWorkspace=async(actor:WorkContext,asOf:string,query:CollectionQuery={},provided?:SqlDatabase)=>{if(provided){await requireFinancePurchasedRead(provided,actor,"finance.receivables");return nativeCollections(provided).collectionWorkspace(actor,asOf,query);}return withFinancePurchasedRead(actor,db=>nativeCollections(db).collectionWorkspace(actor,asOf,query),"finance.receivables");};
export const cashDueForecast=async(actor:WorkContext,input:{chartId:string;asOf:string},provided?:SqlDatabase)=>{if(provided){await requireFinancePurchasedRead(provided,actor,"finance.banking");return nativeCollections(provided).cashDueForecast(actor,input);}return withFinancePurchasedRead(actor,db=>nativeCollections(db).cashDueForecast(actor,input),"finance.banking");};
