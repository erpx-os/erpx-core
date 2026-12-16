import {nativeFinanceLockEffect} from './native-finance-lock';
import {withFinancePurchasedCommand,withFinancePurchasedRead} from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceBankAutomation } from '@erpx/collaboration-server/public/native/native-finance-bank-automation';
import {nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceReadStatement,nativeFinanceGuard} from './native-finance-read';
import {financeCommandReceipts} from "@erpx/workflow-server/public/finance-command-receipts";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";
import type { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { isTransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommandCommit,nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { samePerson } from "@erpx/platform-contracts/iam";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import {importBankStatement} from '@erpx/finance-server/public/finance';
import type {financeReviewSchema} from "@erpx/finance-server/domain/review";
import { requireFinanceTool } from "@erpx/finance-server/public/finance-company-tools";
import { readListPage } from "@erpx/work-projection-server/public/list-page";
import {createBankAutomation} from '@erpx/finance-server/application/bank-automation';
import type {BankRow,LedgerRow,BankAutomationQuery,bankCsvMappingSchema,bankCsvImportSchema,bankMatchGroupSchema} from '@erpx/finance-server/domain/bank-automation';
export {bankCsvMappingSchema,bankCsvImportSchema,bankMatchGroupSchema} from '@erpx/finance-server/domain/bank-automation';
export type {BankAutomationQuery} from '@erpx/finance-server/domain/bank-automation';
// Cash-availability predicate lives in the native cash-lines picker kind.
async function replay<Result=Record<string,unknown>>(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  input: unknown,
) {
  const r = await financeCommandReceipts(db).record(key);
  return r
    ? replayCommand<Result>(
        db,
        actor,
        key,
        operation,
        r.record_id,
        input,
      )
    : null;
}
function nativeBankAutomation(provided?:SqlDatabase,owned=false){let write:SqlDatabase;const transaction=async<T>(run:()=>Promise<T>,message:string):Promise<T>=>{if(owned)return run();if(!isTransactionalSqlDatabase(write))throw new ApiError(503,'TRANSACTION_REQUIRED',message);return financeTransaction(write,async tx=>{const prior=write;write=tx;try{return await run()}finally{write=prior}})};return createBankAutomation({error:(...args)=>new ApiError(...args),permission:requirePermission,samePerson,ready:async actor=>{write=provided??(await holdingResources(actor.holdingId)).write},now:Date.now,id:()=>crypto.randomUUID(),hash:sha256,tool:actor=>requireFinanceTool(write,actor.companyId,'bank_automation'),replay:<Result>(actor:WorkContext,key:string,op:string,input:unknown)=>replay<Result>(write,actor,key,op,input),reviewReplay:(actor,key,op,id,input)=>replayCommand(write,actor,key,op,id,input),mappedTransaction:run=>transaction(run,'Mapped imports require PostgreSQL.'),reviewTransaction:run=>transaction(run,'Bank match approval requires PostgreSQL.'),importStatement:(actor,input,key)=>importBankStatement(actor,input,key,write),mappingCommit:async(facts)=>{const {actor,key,op,input,id}=facts;return nativeFinanceCommit(write, actor, key, op, input, id, 1, { id }, 'collab_bank_csv_mapping_insert', [id, actor.companyId, input.name, JSON.stringify(input), actor.userId, Date.now()]);},
mapping:async(actor,mappingId)=>nativeFinanceReadFirst<{ columns_json: string }>('finance_rd_bank_csv_columns',[mappingId, actor.companyId],write),
account:async(actor,accountId)=>nativeFinanceReadFirst<{ currency: string }>('finance_rd_account_currency',[accountId, actor.companyId],write),
importedFile:async(actor,accountId,fileHash)=>nativeFinanceReadFirst<{statement_number:string}>('finance_rd_bank_imported_file',[actor.companyId,accountId,fileHash],write),
importCommit:async(facts)=>{const {actor,key,op,input,statement,fileHash}=facts;return nativeFinanceCommit(write, actor, key, op, input, String(statement.id), 1, { ...statement, fileHash }, 'collab_bank_import_file_insert', [crypto.randomUUID(), actor.companyId, input.bankAccountId, input.mappingId, fileHash, statement.id, Date.now()]);},
bank:async(actor,id)=>nativeFinanceReadFirst<BankRow>('finance_rd_fin4_bank_txn_row',[id, actor.companyId],write),
line:async(actor,id)=>nativeFinanceReadFirst<LedgerRow>('finance_rd_bank_cash_journal_line',[id, actor.companyId],write),
proposeCommit:async(facts)=>{const {actor,key,op,input,id,source,now,allocations}=facts;return nativeFinanceCommandCommit(
    write,
    actor,
    key,
    op,
    input,
    id,
    1,
    { id, status: "proposed", version: 1 },
    [
        await nativeFinanceBankAutomation(write, actor.companyId).matchGroupInsert([id, actor.companyId, source.currency, source.hash, JSON.stringify({ input, source }), actor.userId, now, now,]),
      ...(await Promise.all(allocations.map(a=>nativeFinanceBankAutomation(write, actor.companyId).matchAllocationInsert([a.id,id,a.bankId,a.lineId,a.amount,now])))),
    ],
  );},
group:async(actor,id)=>nativeFinanceLockEffect('finance_lock_bank_match_groups_rowu', [id, actor.companyId], write)
      .first<{
        version: number;
        status: string;
        source_hash: string;
        explanation_json: string;
        proposed_by: string;
      }>(),
decisionCommit:async(facts)=>{const {actor,id,input,key,op,group,prepared,current,action,status,now}=facts;    const steps = [];
    if (action === "confirm") {
      for (const b of current!.banks)
        steps.push(
          nativeFinanceGuard('finance_guard_bank_txn_open_version',key,`bank-${b.id}`,[b.id, actor.companyId, b.version]),
            await nativeFinanceBankAutomation(write, actor.companyId).txnMatch([id, b.id]),
        );
      for (const l of current!.lines)
        steps.push(
          nativeFinanceGuard('finance_guard_journal_posted_version',key,`journal-${l.id}`,[l.journal_id, actor.companyId, l.version]),
            await nativeFinanceBankAutomation(write, actor.companyId).matchTargetInsert([l.id, id]),
        );
    } else if (action === "reverse") {
      for (const b of prepared.input.bankTransactionIds)
        steps.push(
          nativeFinanceGuard('finance_guard_bank_txn_matched_group',key,`matched-${b}`,[b, actor.companyId, id],
          ),
            await nativeFinanceBankAutomation(write, actor.companyId).txnUnmatch([b]),
        );
      steps.push(
          await nativeFinanceBankAutomation(write, actor.companyId).matchTargetDelete([id]),
      );
    }
    steps.push(
        await nativeFinanceBankAutomation(write, actor.companyId).matchGroupDecision([status, status, actor.userId, status, actor.userId, now, id]),
    );
    return nativeFinanceCommandCommit(
      write,
      actor,
      key,
      op,
      input,
      id,
      group.version + 1,
      { id, status, version: group.version + 1 },
      steps,
    );},
picker:async(actor,query,chart,search,cashSearch)=>{
  const [bankPlan, groupsPlan, cashPlan] = await Promise.all([
    nativeFinanceReadStatement('finance_rd_bank_automation_unmatched_paged',[actor.companyId,chart,chart,search,search]),
    nativeFinanceReadStatement('finance_rd_bank_automation_match_groups_paged',[actor.companyId]),
    nativeFinanceReadStatement('finance_rd_bank_automation_cash_lines_paged',[actor.companyId,chart,chart,cashSearch,cashSearch]),
  ]);
  const [mappings, groups, rows, targets] = await Promise.all([
    nativeFinanceReadAll<Record<string, unknown>>('finance_rd_bank_csv_mapping_list',[actor.companyId],write),
    readListPage<Record<string, unknown> & { id: string; page_key: string }>(
      write,
      {
        sql: groupsPlan.sql,
        args: [...groupsPlan.values],
        descending: true,
        cursor: query.groupCursor,
        scope: [actor.companyId, "finance-bank-match-groups"],
      },
    ),
    readListPage<BankRow & { page_key: string }>(write, {
      sql: bankPlan.sql,
      args: [...bankPlan.values],
      cursor: query.bankCursor,
      scope: [actor.companyId, "finance-bank-unmatched", chart, search],
    }),
    readListPage<LedgerRow & { page_key: string }>(write, {
      sql: cashPlan.sql,
      args: [...cashPlan.values],
      descending: true,
      cursor: query.cashCursor,
      scope: [actor.companyId, "finance-bank-cash-lines", chart, cashSearch],
    }),
  ]);
return {mappings:mappings.results,groups,rows,targets};},
candidates:async(actor,chart,ids)=>{  const cashArgs = [actor.companyId, chart, chart];
return (await nativeFinanceReadAll<{id:string;exact_count:number;exact_id:string|null;same_day_count:number;same_day_amount:string;same_day_ids:string}>('finance_rd_bank_match_candidates',[...cashArgs,actor.companyId,ids.join(',')],write)).results;},
suggestionTargets:async(actor,chart,suggestedIds)=>{  const cashArgs = [actor.companyId, chart, chart];
return (await nativeFinanceReadAll<LedgerRow>('finance_rd_bank_suggestion_targets',[...cashArgs,suggestedIds.join(',')],write)).results;}});}
export const createBankCsvMapping=(actor:WorkContext,input:z.infer<typeof bankCsvMappingSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.bank-mapping.create",purpose:"new-work",capability:"finance.banking"},tx=>nativeBankAutomation(tx,Boolean(tx)).createBankCsvMapping(actor,input,key));
export const importMappedBankCsv=(actor:WorkContext,input:z.infer<typeof bankCsvImportSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.bank-csv.import",purpose:"settle-existing",capability:"finance.banking"},tx=>nativeBankAutomation(tx,Boolean(tx)).importMappedBankCsv(actor,input,key));
export const proposeBankMatchGroup=(actor:WorkContext,input:z.infer<typeof bankMatchGroupSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.bank-group.propose",purpose:"settle-existing",capability:"finance.banking"},tx=>nativeBankAutomation(tx,Boolean(tx)).proposeBankMatchGroup(actor,input,key));
export const decideBankMatchGroup=(actor:WorkContext,id:string,input:z.infer<typeof financeReviewSchema>,action:'confirm'|'reverse'|'reject',key:string)=>withFinancePurchasedCommand(actor,{key,operation:`finance.bank-group.${action}`,purpose:"settle-existing",capability:"finance.banking"},tx=>nativeBankAutomation(tx,Boolean(tx)).decideBankMatchGroup(actor,id,input,action,key));
export const bankAutomationWorkspace=(actor:WorkContext,query:BankAutomationQuery={})=>withFinancePurchasedRead(actor,db=>nativeBankAutomation(db).bankAutomationWorkspace(actor,query),"finance.banking");
