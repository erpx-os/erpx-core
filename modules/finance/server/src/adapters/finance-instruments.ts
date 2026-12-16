import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceInstruments } from '@erpx/collaboration-server/public/native/native-finance-instruments';
import "server-only";
import type { z } from "zod";
import { samePerson } from "@erpx/platform-contracts/iam";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { financeTransaction, financeOwnedTransaction } from "@erpx/finance-server/public/finance-transactions";
import { requireFinanceTool } from "@erpx/finance-server/public/finance-company-tools";
import { requireFinanceMoneyScale } from "@erpx/finance-server/public/finance-money-policy";
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import { prepareOwnedJournalReversal } from "@erpx/finance-server/public/finance-owned-reversal";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";

import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import {createFinanceInstruments,type InstrumentRepository} from '@erpx/finance-server/application/instruments';
import type {InstrumentRow as Row,instrumentEditionSchema} from '@erpx/finance-server/domain/instruments';
import type {instrumentDecisionSchema,instrumentReversalSchema} from '@erpx/finance-server/domain/instrument-decisions';
import type {instrumentRunSchema} from '@erpx/finance-server/domain/due-inputs';
export {instrumentEditionSchema} from '@erpx/finance-server/domain/instruments';
export {instrumentDecisionSchema,instrumentReversalSchema} from '@erpx/finance-server/domain/instrument-decisions';
export {instrumentRunSchema} from '@erpx/finance-server/domain/due-inputs';
function nativeInstrumentRepository(db:SqlDatabase):InstrumentRepository{const journals=new Map<string,Awaited<ReturnType<typeof prepareJournal>>>(),reversals=new Map<string,Awaited<ReturnType<typeof prepareOwnedJournalReversal>>>();return {moneyScale:(companyId,currency)=>requireFinanceMoneyScale(db,companyId,currency),tool:companyId=>requireFinanceTool(db,companyId,'instruments'),replay:(actor,key,op,id,input)=>replayCommand(db,actor,key,op,id,input),prepareJournal:async(actor,input,key,status)=>{const prepared=await prepareJournal(db,actor,input,key,status);const id=String(prepared.result.id);journals.set(id,prepared);return id},prepareReversal:async(actor,journalId,sourceType,id,input,key)=>{const prepared=await prepareOwnedJournalReversal(db,actor,journalId,sourceType,id,input,key);reversals.set(prepared.id,prepared);return prepared.id},edition:async(actor,id)=>nativeFinanceReadFirst<Row>('finance_rd_instrument_edition_row',[id,actor.companyId],db),
chart:async(actor,chartId)=>nativeFinanceReadFirst<Row>('finance_rd_instrument_chart_point',[chartId,actor.companyId],db),
secondary:async(actor,chartId)=>nativeFinanceReadFirst('finance_rd_secondary_chart_rule_approved',[actor.companyId,chartId],db),
accounts:async(actor,chartId,ids)=>(await nativeFinanceReadAll<Row>('finance_rd_instrument_accounts',[actor.companyId,chartId,JSON.stringify(ids)],db)).results,
bank:async(actor,bankId)=>nativeFinanceReadFirst<Row>('finance_rd_instrument_bank',[bankId, actor.companyId],db),
history:async(id)=>(await nativeFinanceReadAll<Row>('finance_rd_instrument_history',[id],db)).results,
pendingRuns:async(id)=>nativeFinanceReadFirst('finance_rd_instrument_pending_runs',[id],db),
prepareEditionCommit:async(facts)=>{const {actor,input,key,op,id,e,now}=facts;return nativeFinanceCommit(db, actor, key, op, input, id, 1, { id, status: "draft", version: 1, principal: e.calculation.principal }, 'collab_instrument_edition_insert', [id, actor.companyId, e.parent?.root_id ?? id, e.parent?.id ?? null, input.kind, input.number, input.name, input.chartId, Number(e.parent?.edition ?? 0) + 1, JSON.stringify(input), JSON.stringify(e.calculation), e.hash, actor.userId, input.reason, now, now]);},
decideEditionCommit:async(facts)=>{const {actor,id,input,key,op,e,journalId,status,parentUpdatedAt,updatedAt}=facts;const journal=journalId?journals.get(journalId):null;      const steps: SqlStatement[] = [];
    if (e?.parent)
      steps.push(
          await nativeFinanceInstruments(db, actor.companyId).editionSupersede([parentUpdatedAt!, e.parent.id]),
      );
    if (journal) steps.push(...journal.steps);
    if (e?.bank && journal)
      steps.push(
          await nativeFinanceInstruments(db, actor.companyId).bankMatch([journal.result.id, e.bank.id]),
      );
    steps.push(
      nativeFinanceGuard(
        'finance_guard_instrument_edition_draft',
        key,
        "instrument-version",
        [id, actor.companyId, input.expectedVersion],
      ),
    );
    return nativeFinanceCommit(
      db,
      actor,
      key,
      op,
      input,
      id,
      input.expectedVersion + 1,
      {
        id,
        status: status,
        version: input.expectedVersion + 1,
        journalId: journal?.result.id ?? null,
      },
      'collab_instrument_edition_decision',
      [status, actor.userId, journal?.result.id ?? null, updatedAt, id],
      steps,
    );},
prepareRunCommit:async(facts)=>{const {actor,id,input,key,op,runId,e,now}=facts;return nativeFinanceCommit(db, actor, key, op, { id, input }, runId, 1, { id: runId, status: "draft", version: 1, result: e.result }, 'collab_instrument_run_insert', [runId, actor.companyId, id, input.kind, e.ordinal, JSON.stringify(input), JSON.stringify(e.result), e.hash, input.bankTransactionId, actor.userId, input.reason, now, now]);},
run:async(actor,id)=>nativeFinanceReadFirst<Row>('finance_rd_instrument_run_row',[id,actor.companyId],db),
decideRunCommit:async(facts)=>{const {actor,id,input,key,op,row,run,journalId,status,agreementStatus,agreementUpdatedAt,updatedAt}=facts;const journal=journalId?journals.get(journalId):null;    const steps = journal
      ? [
          ...journal.steps,
            await nativeFinanceInstruments(db, actor.companyId).bankMatch2([journal.result.id, run.bank_transaction_id]),
            await nativeFinanceInstruments(db, actor.companyId).editionAgree([agreementStatus, agreementUpdatedAt!, row.id,]),
        ]
      : [];
    steps.push(
      nativeFinanceGuard(
        'finance_guard_instrument_run_draft',
        key,
        "instrument-run-version",
        [id, actor.companyId, input.expectedVersion],
      ),
    );
    return nativeFinanceCommit(
      db,
      actor,
      key,
      op,
      input,
      id,
      input.expectedVersion + 1,
      {
        id,
        status: status,
        version: input.expectedVersion + 1,
        journalId: journal?.result.id ?? null,
      },
      'collab_instrument_run_decision',
      [status, actor.userId, journal?.result.id ?? null, updatedAt, id],
      steps,
    );},
laterRuns:async(id,ordinal)=>nativeFinanceReadFirst('finance_rd_instrument_later_runs',[id,ordinal],db),
laterEdition:async(id)=>nativeFinanceReadFirst('finance_rd_instrument_draft_child_edition',[id],db),
reverseRunCommit:async(facts)=>{const {actor,id,input,key,op,row,run,reversalId,now}=facts;const reversal=reversals.get(reversalId)!;return nativeFinanceCommit(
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
      'collab_instrument_run_reverse',
      [run.bank_transaction_id, reversal.id, now, id, now, row.id],
      [
        ...reversal.steps,
        nativeFinanceGuard('finance_guard_instrument_bank_match', key, "instrument-bank-owned", [run.bank_transaction_id, actor.companyId, run.journal_id]),
      ],
    );}}}
function nativeInstruments(ownedTransaction?:SqlDatabase,readDatabase?:SqlDatabase){return createFinanceInstruments({error:(...args)=>new ApiError(...args),permission:requirePermission,samePerson,now:Date.now,hash:sha256,transaction:async(actor,run)=>ownedTransaction?run(nativeInstrumentRepository(ownedTransaction)):financeTransaction((await holdingResources(actor.holdingId)).write,db=>run(nativeInstrumentRepository(db))),ownedTransaction:async(actor,run)=>financeOwnedTransaction((await holdingResources(actor.holdingId)).write,ownedTransaction,db=>run(nativeInstrumentRepository(db))),workspace:async actor=>{const write=readDatabase??(await holdingResources(actor.holdingId)).write;  const [editions, runs, accounts, periods, bank] = await Promise.all([
    nativeFinanceReadAll<Row>('finance_rd_instrument_edition_list',[actor.companyId],write),
    nativeFinanceReadAll<Row>('finance_rd_instrument_run_list',[actor.companyId],write),
    nativeFinanceReadAll<Row>('finance_rd_instrument_account_options',[actor.companyId],write),
    nativeFinanceReadAll<Row>('finance_rd_asset_policy_workspace_periods',[actor.companyId],write),
    nativeFinanceReadAll<Row>('finance_rd_instrument_workspace_bank',[actor.companyId],write),
  ]);
  return {
    editions: editions.results,
    runs: runs.results,
    accounts: accounts.results,
    periods: periods.results,
    bank: bank.results,
  };}})}
export const prepareInstrument=(actor: WorkContext,raw: z.input<typeof instrumentEditionSchema>,key: string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.instrument.prepare",purpose:"new-work",capability:"finance.advanced"},tx=>nativeInstruments(tx).prepareInstrument(actor,raw,key));
export const decideInstrument=(actor: WorkContext,id: string,raw: z.input<typeof instrumentDecisionSchema>,action: "approve" | "reject",key: string)=>withFinancePurchasedCommand(actor,{key,operation:`finance.instrument.${action}`,purpose:"settle-existing",capability:"finance.advanced"},tx=>nativeInstruments(tx).decideInstrument(actor,id,raw,action,key));
export const prepareInstrumentRun=(actor: WorkContext,id: string,raw: z.input<typeof instrumentRunSchema>,key: string,ownedTransaction?:SqlDatabase)=>withFinancePurchasedCommand(actor,{key,operation:"finance.instrument-run.prepare",purpose:"settle-existing",capability:"finance.advanced"},tx=>nativeInstruments(tx).prepareInstrumentRun(actor,id,raw,key),ownedTransaction);
export const decideInstrumentRun=(actor: WorkContext,id: string,raw: z.input<typeof instrumentDecisionSchema>,action: "post" | "reject",key: string)=>withFinancePurchasedCommand(actor,{key,operation:`finance.instrument-run.${action}`,purpose:"settle-existing",capability:"finance.advanced"},tx=>nativeInstruments(tx).decideInstrumentRun(actor,id,raw,action,key));
export const reverseInstrumentRun=(actor: WorkContext,id: string,raw: z.input<typeof instrumentReversalSchema>,key: string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.instrument-run.reverse",purpose:"settle-existing",capability:"finance.advanced"},tx=>nativeInstruments(tx).reverseInstrumentRun(actor,id,raw,key));
export const instrumentWorkspace=(actor: WorkContext)=>withFinancePurchasedRead(actor,db=>nativeInstruments(undefined,db).instrumentWorkspace(actor),"finance.advanced");
