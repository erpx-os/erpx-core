import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import type { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommandCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import { prepareOwnedJournalReversal } from "@erpx/finance-server/public/finance-owned-reversal";
import { financeReviewSchema } from "@erpx/finance-server/public/finance-books";
import { samePerson } from "@erpx/platform-contracts/iam";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {createBookAdjustments,type BookAdjustmentRepository} from '@erpx/finance-server/application/book-adjustments';
import type {BookAdjustmentRow as Row,bookAdjustmentSchema,bookAdjustmentReversalSchema} from '@erpx/finance-server/domain/book-adjustments';
import {nativeWorkflowWrite} from '@erpx/workflow-server/public/native-workflow-evidence';
import { financeBookAdjustments } from '@erpx/collaboration-server/public/native/native-finance-book-adjustments';
export {bookAdjustmentSchema,bookAdjustmentReversalSchema} from '@erpx/finance-server/domain/book-adjustments';
async function nativeBookAdjustmentWorkspace(write:SqlDatabase,actor:WorkContext){  return (await nativeFinanceReadAll<Row>('finance_rd_book_adj_workspace_list',[actor.companyId],write)).results;}
async function nativeBookAdjustmentConsole(write:SqlDatabase,actor:WorkContext){  const [rows, books, accounts, sources, periods] = await Promise.all([
    nativeBookAdjustmentWorkspace(write,actor),
    nativeFinanceReadAll<Row>('finance_rd_book_adj_chart_list',[actor.companyId],write),
    nativeFinanceReadAll<Row>('finance_rd_book_adj_account_options',[actor.companyId],write),
    nativeFinanceReadAll<Row>('finance_rd_book_adj_posted_journals',[actor.companyId],write),
    nativeFinanceReadAll<Row>('finance_rd_book_adj_open_periods',[actor.companyId],write),
  ]);
  return {
    rows,
    books: books.results,
    accounts: accounts.results,
    sources: sources.results,
    periods: periods.results,
  };}
function nativeAdjustmentRepository(db:SqlDatabase):BookAdjustmentRepository{const journals=new Map<string,Awaited<ReturnType<typeof prepareJournal>>>(),reversals=new Map<string,Awaited<ReturnType<typeof prepareOwnedJournalReversal>>>();return {replay:(actor,key,op,id,input)=>replayCommand(db,actor,key,op,id,input),source:async(actor,primaryJournalId,chartId)=>nativeFinanceReadFirst<Row>('finance_rd_book_adj_journal_row',[primaryJournalId,actor.companyId,chartId],db),
accounts:async(actor,chartId,ids)=>(await nativeFinanceReadAll<Row>('finance_rd_book_adjustment_accounts',[actor.companyId,chartId,ids.join(',')],db)).results,
validateJournal:async(actor,input,id,currency,key)=>{    await prepareJournal(
      db,
      actor,
      {
        ...input,
        currency: currency,
        sourceType: "book_adjustment",
        sourceId: id,
        memo: input.reason,
        isOpening: false,
      },
      key,
    ); },
prepareCommit:async(facts)=>{const {actor,input,key,op,id,source,createdAt,updatedAt}=facts;return nativeFinanceCommandCommit(
      db,
      actor,
      key,
      op,
      input,
      id,
      1,
      { id, status: "draft", version: 1, sourceHash: source.hash },
      [
        await financeBookAdjustments(db, actor.companyId).create({ id, companyId: actor.companyId, chartId: input.chartId, primaryJournalId: input.primaryJournalId, sourceVersion: source.source.version, contentJson: JSON.stringify(input), sourceHash: source.hash, preparedBy: actor.userId, reason: input.reason, createdAt, updatedAt }),
      ],
    );},
row:async(actor,id)=>nativeFinanceReadFirst<Row>('finance_rd_book_adjustment_row',[id, actor.companyId],db),
preparePosting:async(actor,content,id,currency,key)=>{const journal=await prepareJournal(
            db,
            actor,
            {
              ...content,
              currency: currency,
              sourceType: "book_adjustment",
              sourceId: id,
              memo: content.reason,
              isOpening: false,
            },
            key,
            "posted",
          )
;journals.set(String(journal.result.id),journal);return String(journal.result.id);},
decisionCommit:async(facts)=>{const {actor,id,input,key,op,status,version,journalId,updatedAt,evidenceId,inputHash,evidenceAt}=facts;const journal=journalId?journals.get(journalId):null; return nativeFinanceCommandCommit(
      db,
      actor,
      key,
      op,
      input,
      id,
      version,
      { id, status, version, journalId: journal?.result.id ?? null },
      [
        nativeFinanceGuard('finance_guard_book_adjustment_draft', key, "adjustment-version", [id, actor.companyId, input.expectedVersion]),
        ...(journal?.steps ?? []),
        await financeBookAdjustments(db, actor.companyId).decide({ status, version, reviewedBy: actor.userId, journalId: journal?.result.id ?? null, updatedAt, id }),
        nativeWorkflowWrite('wf_native_finance_book_adjustment_effects_4', [evidenceId, key, id, op, actor.userId, actor.assignmentId, input.expectedVersion, inputHash, evidenceAt]),
      ],
    );},
rowForReversal:async(actor,id)=>nativeFinanceReadFirst<Row>('finance_rd_book_adjustment_row',[id, actor.companyId],db),
prepareReversal:async(actor,journalId,id,input,key)=>{    const reversal = await prepareOwnedJournalReversal(
      db,
      actor,
      journalId,
      "book_adjustment",
      id,
      input,
      key,
    );reversals.set(reversal.id,reversal);return reversal.id;},
reverseCommit:async(facts)=>{const {actor,id,input,key,op,reversalId,updatedAt}=facts;const reversal=reversals.get(reversalId)!;return nativeFinanceCommandCommit(
      db,
      actor,
      key,
      op,
      input,
      id,
      input.expectedVersion + 1,
      {
        id,
        status: "reversed",
        version: input.expectedVersion + 1,
        reversalJournalId: reversal.id,
      },
      [
        nativeFinanceGuard('finance_guard_book_adjustment_posted', key, "adjustment-version", [id, actor.companyId, input.expectedVersion]),
        ...reversal.steps,
        await financeBookAdjustments(db, actor.companyId).reverse({ reversalId: reversal.id, reason: input.reason, updatedAt, id }),
      ],
    );}}}
function nativeAdjustments(provided?:SqlDatabase){let write:SqlDatabase;return createBookAdjustments({error:(...args)=>new ApiError(...args),permission:requirePermission,samePerson,now:Date.now,id:()=>crypto.randomUUID(),hash:sha256,ready:async actor=>{write=provided??(await holdingResources(actor.holdingId)).write},transaction:async(actor,run)=>provided?run(nativeAdjustmentRepository(provided)):financeTransaction((await holdingResources(actor.holdingId)).write,db=>run(nativeAdjustmentRepository(db))),workspace:actor=>nativeBookAdjustmentWorkspace(write,actor),console:actor=>nativeBookAdjustmentConsole(write,actor)})}
export const prepareBookAdjustment=(actor:WorkContext,raw:z.input<typeof bookAdjustmentSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.book-adjustment.prepare",purpose:"settle-existing",capability:"finance.advanced"},tx=>nativeAdjustments(tx).prepareBookAdjustment(actor,raw,key));
export const decideBookAdjustment=(actor:WorkContext,id:string,raw:z.input<typeof financeReviewSchema>,action:'post'|'reject',key:string)=>withFinancePurchasedCommand(actor,{key,operation:`finance.book-adjustment.${action}`,purpose:"settle-existing",capability:"finance.advanced"},tx=>nativeAdjustments(tx).decideBookAdjustment(actor,id,raw,action,key));
export const reverseBookAdjustment=(actor:WorkContext,id:string,raw:z.input<typeof bookAdjustmentReversalSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.book-adjustment.reverse",purpose:"settle-existing",capability:"finance.advanced"},tx=>nativeAdjustments(tx).reverseBookAdjustment(actor,id,raw,key));
export const bookAdjustmentWorkspace=(actor:WorkContext,provided?:SqlDatabase)=>provided?nativeAdjustments(provided).bookAdjustmentWorkspace(actor):withFinancePurchasedRead(actor,db=>nativeAdjustments(db).bookAdjustmentWorkspace(actor),"finance.advanced");
export const bookAdjustmentConsoleWorkspace=(actor:WorkContext,provided?:SqlDatabase)=>provided?nativeAdjustments(provided).bookAdjustmentConsoleWorkspace(actor):withFinancePurchasedRead(actor,db=>nativeAdjustments(db).bookAdjustmentConsoleWorkspace(actor),"finance.advanced");
