import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceIntercompany } from '@erpx/collaboration-server/public/native/native-finance-intercompany';
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import { groupCompanyPurchases, groupRecordPurchases, groupHistoryPredicate } from "@erpx/finance-server/adapters/group-purchase-sources";
import "server-only";
import type { z } from "zod";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import {decimalToMinor} from '@erpx/finance-server/public/money-primitives';
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommandCommit,nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import {createIntercompanyService} from '@erpx/finance-server/application/intercompany';
import type {DecisionAction,IntercompanyRow,GroupEntity,groupEntitySchema,intercompanyTransactionSchema,intercompanyDecisionSchema} from '@erpx/finance-server/domain/intercompany';
import {financeIntercompanyActiveCompany} from '@erpx/organization-server/public/finance-intercompany-sources';
export {groupEntitySchema,intercompanyTransactionSchema,intercompanyDecisionSchema} from '@erpx/finance-server/domain/intercompany';
export type {GroupEntity,IntercompanyRow} from '@erpx/finance-server/domain/intercompany';
function nativeIntercompany(provided?:SqlDatabase){let write:SqlDatabase;let historySql:(company:string)=>string=()=>"TRUE";return createIntercompanyService({error:(...args)=>new ApiError(...args),permission:requirePermission,allowed:hasPermission,ready:async actor=>{historySql=await groupHistoryPredicate();write=provided??(await holdingResources(actor.holdingId)).write},amount:decimalToMinor,now:Date.now,replay:(actor,key,op,id,input)=>replayCommand(write,actor,key,op,id,input),entities:async(actor,targetCompanyId)=>(await nativeFinanceReadAll<{ company_id: string }>('finance_rd_intercompany_entities',[actor.holdingId, actor.companyId, targetCompanyId],write)).results,
transaction:async(actor,id)=>nativeFinanceReadFirst<IntercompanyRow>(historySql('intercompany')==="TRUE"?'finance_rd_intercompany_point':'finance_rd_intercompany_point_enforced',[id, actor.holdingId],write),
journal:async(id,companyId,currency)=>nativeFinanceReadFirst('finance_rd_intercompany_journal',[id, companyId, currency],write),
workspace:async(actor)=>{  const [transactions, groupEntities, availableCompanies] = await Promise.all([
    nativeFinanceReadAll<IntercompanyRow>(historySql('intercompany')==="TRUE"?'finance_rd_intercompany_workspace':'finance_rd_intercompany_workspace_enforced',[actor.holdingId],write),
    nativeFinanceReadAll<GroupEntity>('finance_rd_intercompany_workspace_entities',[actor.holdingId],write),
    (await nativeFinanceReadAll<{company_id:string;display_name:string}>('finance_rd_intercompany_available_companies',[actor.holdingId],write)).results,
  ]);
return {transactions:transactions.results,groupEntities:groupEntities.results,availableCompanies};},
company:(id)=>financeIntercompanyActiveCompany(write,id),
existingEntity:async(actor,companyId)=>nativeFinanceReadFirst<{ id: string }>('finance_rd_intercompany_existing_entity',[actor.holdingId, companyId],write),
createEntityCommit:async(facts)=>{const {actor,input,key,id,now}=facts;return nativeFinanceCommandCommit(write, actor, key, "finance.group-entity.create", input, id, 1, { id, companyId: input.companyId, status: "active", version: 1 }, [
    nativeFinanceGuard('finance_guard_intercompany_entity_unique', key, "group-entity-unique", [actor.holdingId, input.companyId]),
    await nativeFinanceIntercompany(write, actor.companyId).groupEntity([id, actor.holdingId, input.companyId, input.reportingName, input.functionalCurrency, actor.userId, now, now]),
  ]);},
createCommit:async(facts)=>{const {actor,input,key,id,now,result,amount}=facts;return nativeFinanceCommit(write, actor, key, "finance.intercompany.create", input, id, 1, result, 'collab_finance_intercompany_create', [
    id, actor.holdingId, actor.companyId, input.targetCompanyId, input.reference, input.currency, amount, input.sourceJournalId ?? null, input.targetJournalId ?? null, actor.userId, now,
    `intercompany-event-${key}`, id, actor.holdingId, "created", null, "unmatched", actor.userId, 1, "Intercompany item prepared for independent matching.", JSON.stringify({ sourceJournalId: input.sourceJournalId ?? null, targetJournalId: input.targetJournalId ?? null }), now,
  ]);},
previousActor:async(id)=>nativeFinanceReadFirst<{ actor_id: string }>('finance_rd_intercompany_previous_actor',[id],write),
decisionCommit:async(facts)=>{const {actor,id,input,key,rule,row,version,now,result}=facts;
  return nativeFinanceCommit(write, actor, key, rule.operation, input, id, version, result, 'collab_finance_intercompany_decide', [
    rule.to, id, actor.holdingId,
    `intercompany-event-${key}`, id, actor.holdingId, rule.event, row.status, rule.to, actor.userId, version, input.reason, JSON.stringify({ previousVersion: input.expectedVersion }), now,
  ], [
    nativeFinanceGuard('finance_guard_intercompany_version', key, "intercompany-version", [id, actor.holdingId, rule.from, input.expectedVersion]),
    nativeFinanceGuard('finance_guard_intercompany_event_independent', key, "intercompany-independent", [id, id, actor.userId]),
  ]);},
detail:async(actor,id)=>nativeFinanceReadFirst<IntercompanyRow>(historySql('intercompany')==="TRUE"?'finance_rd_intercompany_point':'finance_rd_intercompany_point_enforced',[id, actor.holdingId],write)})}
export const intercompanyWorkspace=(actor:WorkContext,provided?:SqlDatabase)=>provided?nativeIntercompany(provided).intercompanyWorkspace(actor):withFinancePurchasedRead(actor,db=>nativeIntercompany(db).intercompanyWorkspace(actor),"finance.advanced");
export const createGroupEntity=(actor:WorkContext,input:z.infer<typeof groupEntitySchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.group-entity.create",purpose:"new-work",capability:"finance.advanced",companyPurchases:()=>Promise.resolve(groupCompanyPurchases([input.companyId]))},tx=>nativeIntercompany(tx).createGroupEntity(actor,input,key));
export const createIntercompany=(actor:WorkContext,input:z.infer<typeof intercompanyTransactionSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:"finance.intercompany.create",purpose:"new-work",capability:"finance.advanced",companyPurchases:()=>Promise.resolve(groupCompanyPurchases([actor.companyId,input.targetCompanyId]))},tx=>nativeIntercompany(tx).createIntercompany(actor,input,key));
export const decideIntercompany=(actor:WorkContext,id:string,action:DecisionAction,input:z.infer<typeof intercompanyDecisionSchema>,key:string)=>withFinancePurchasedCommand(actor,{key,operation:`finance.intercompany.${action}`,purpose:"settle-existing",capability:"finance.advanced",companyPurchases:db=>groupRecordPurchases(db,actor,"intercompany",id)},tx=>nativeIntercompany(tx).decideIntercompany(actor,id,action,input,key));
export const intercompanyDetail=(actor:WorkContext,id:string,provided?:SqlDatabase)=>provided?nativeIntercompany(provided).intercompanyDetail(actor,id):withFinancePurchasedRead(actor,db=>nativeIntercompany(db).intercompanyDetail(actor,id),"finance.advanced");
