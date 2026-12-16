import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import { groupCompanyPurchases, groupRecordPurchases, requireGroupCompanyHistory, groupHistoryPredicate } from "@erpx/finance-server/adapters/group-purchase-sources";
import "server-only";
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import type { z } from "zod";
import { decimalToUnits } from "@erpx/platform-contracts/money";
import { samePerson } from "@erpx/platform-contracts/iam";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";
import { requireFinanceTool } from "@erpx/finance-server/public/finance-company-tools";
import { requireFinanceMoneyScale } from "@erpx/finance-server/public/finance-money-policy";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {createIntercompanyPairService,type IntercompanyPairRepository} from '@erpx/finance-server/application/intercompany-pairs';
import type {PairFactRow as Row,intercompanyPairSchema,intercompanyPairDecisionSchema} from '@erpx/finance-server/domain/intercompany-pairs';
export {intercompanyPairSchema,intercompanyPairDecisionSchema} from '@erpx/finance-server/domain/intercompany-pairs';
function nativePairRepository(db:SqlDatabase,historySql:(company:string)=>string=()=>"TRUE"):IntercompanyPairRepository{return {moneyScale:(companyId,currency)=>requireFinanceMoneyScale(db,companyId,currency),tool:companyId=>requireFinanceTool(db,companyId,'group_reporting'),replay:(actor,key,op,id,input)=>replayCommand(db,actor,key,op,id,input),entity:async(holdingId,companyId)=>nativeFinanceReadFirst<Row>('finance_rd_group_entity_holding_company',[holdingId, companyId],db),
journal:async(journalId,companyId,currency)=>nativeFinanceReadFirst<Row>('finance_rd_intercompany_journal_posted',[journalId, companyId, currency],db),
lines:async(journalId,accountId,companyId)=>(await nativeFinanceReadAll<Row>('finance_rd_intercompany_pair_lines',[journalId,accountId,companyId],db)).results,
prepareCommit:async(facts)=>{const {actor,key,op,input,id,e,now}=facts;return nativeFinanceCommit(db, actor, key, op, input, id, 1, { id, status: "draft", version: 1 }, 'collab_intercompany_pair_create', [
      id, actor.holdingId, actor.companyId, input.reference, input.source.companyId, input.source.journalId, input.source.accountId,
      input.target.companyId, input.target.journalId, input.target.accountId, input.currency, String(decimalToUnits(input.amount)), JSON.stringify({ input, evidence: e.evidence }), e.hash, actor.userId, input.reason, now, now,
      id, input.source.journalId, input.source.accountId, id, input.target.journalId, input.target.accountId,
    ]);},
pair:async(actor,id)=>nativeFinanceReadFirst<Row>(historySql('pair')==="TRUE"?'finance_rd_intercompany_pair_point':'finance_rd_intercompany_pair_point_enforced',[id, actor.holdingId, actor.companyId],db),
decisionCommit:async(facts)=>{const {actor,id,input,action,key,op,expected,status,now}=facts;
    const guards = [nativeFinanceGuard('finance_guard_intercompany_pair_version', key, "intercompany-pair-version", [id, actor.holdingId, actor.companyId, expected, input.expectedVersion])];
    return nativeFinanceCommit(db, actor, key, op, input, id, input.expectedVersion + 1, { id, status, version: input.expectedVersion + 1 }, action === "confirm" ? 'collab_intercompany_pair_confirm' : 'collab_intercompany_pair_void', [status, actor.userId, now, id, ...(action === "confirm" ? [] : [id])], guards);}};}
function nativePairs(provided?:SqlDatabase,owned=false){return createIntercompanyPairService({error:(...args)=>new ApiError(...args),permission:requirePermission,samePerson,hash:sha256,now:Date.now,transaction:async(actor,run)=>{const historySql=await groupHistoryPredicate();return provided&&owned?run(nativePairRepository(provided,historySql)):financeTransaction(provided??(await holdingResources(actor.holdingId)).write,db=>run(nativePairRepository(db,historySql)))},workspace:async actor=>{const historySql=await groupHistoryPredicate();const write=provided??(await holdingResources(actor.holdingId)).write;  return (await nativeFinanceReadAll<Row>(historySql('pair')==="TRUE"?'finance_rd_intercompany_pair_workspace':'finance_rd_intercompany_pair_workspace_enforced',[actor.holdingId, actor.companyId],write)).results;}});}
export const intercompanyPairSource=async(db:SqlDatabase,actor:WorkContext,input:z.infer<typeof intercompanyPairSchema>)=>{for(const source of [input.source,input.target])await requireGroupCompanyHistory(db,source.companyId);return nativePairs(db).intercompanyPairSource(nativePairRepository(db),actor,input);};
export const prepareIntercompanyPair=(actor:WorkContext,raw:z.input<typeof intercompanyPairSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.intercompany-pair.prepare",purpose:"settle-existing",capability:"finance.advanced",companyPurchases:()=>Promise.resolve(groupCompanyPurchases([raw.source.companyId,raw.target.companyId]))},tx=>nativePairs(tx,true).prepareIntercompanyPair(actor,raw,key));
export const decideIntercompanyPair=(actor:WorkContext,id:string,raw:z.input<typeof intercompanyPairDecisionSchema>,action:'confirm'|'reject'|'reverse',key:string)=>withFinancePurchasedCommand(actor,{key,operation:`finance.intercompany-pair.${action}`,purpose:"settle-existing",capability:"finance.advanced",companyPurchases:db=>groupRecordPurchases(db,actor,"pair",id)},tx=>nativePairs(tx,true).decideIntercompanyPair(actor,id,raw,action,key));
export const intercompanyPairWorkspace=(actor:WorkContext,provided?:SqlDatabase)=>provided?nativePairs(provided).intercompanyPairWorkspace(actor):withFinancePurchasedRead(actor,db=>nativePairs(db).intercompanyPairWorkspace(actor),"finance.advanced");
