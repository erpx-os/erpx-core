import {commercialSeatProjectionAccounts} from '@erpx/identity-access-server/public/commercial-seat-facts';
import {readNativeProjectionFacts,type Lane37Actor,type ProjectionFacts} from './native-lane-37/client';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {executeNativeAll,executeNativeFirst,nativeStatement} from '@erpx/platform-runtime-server/public/native-plan';

import { nativeCommercialOwnerWrite, NativeCommercialOwnerWriteError } from "@erpx/commercial-server/adapters/native-owner-write";
import { nativeCommercialOwnerRead, nativeCommercialOwnerDynamic } from "@erpx/commercial-server/adapters/native-owner-read";
async function ownerWrite(kind: Parameters<typeof nativeCommercialOwnerWrite>[0], values: readonly unknown[], recordId: string, key: string) {
  try { return await nativeCommercialOwnerWrite(kind, values, recordId, 'system', key); }
  catch (error) { if (error instanceof NativeCommercialOwnerWriteError) throw new Error(error.code + ': ' + error.message); throw error; }
}
import {commercialEarliestOriginal} from '@erpx/files-server/public/commercial-usage-facts';
import {commercialEarliestAIUsage} from '@erpx/agent-server/public/commercial-usage-facts';
import 'server-only';
import {createHash,randomUUID} from 'node:crypto';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {createUsageProjectionApplication,type UsageProjectionRepository,type UsageProjectionTransaction} from '@erpx/commercial-server/application/projection';
import type {Binding,SnapshotHeader,MeterRow} from '@erpx/commercial-server/domain/projection';
import {readHoldingUsage} from '@erpx/commercial-server/adapters/usage';
import {readControlSeatSummary} from '@erpx/commercial-server/adapters/seats';
function transaction(tx:SqlDatabase):UsageProjectionTransaction{return {
 principalCoverage:async()=>executeNativeFirst<{since_at:number}>(tx,{sql:await nativeCommercialOwnerRead('projection.principal-coverage'),values:[]}),principalAccounts:async ids=>{return (await commercialSeatProjectionAccounts(tx,ids)).results;},principalEvents:async(end,ids)=>{const events:{id:number;user_id:string;status:string;effective_at:number}[]=[];for(let offset=0;offset<ids.length;offset+=63){const planned=await nativeCommercialOwnerDynamic('projection.principal-events-eval',[end,...ids.slice(offset,offset+63)]);events.push(...(await nativeStatement(tx,{sql:planned.sql,values:planned.values}).all<{id:number;user_id:string;status:string;effective_at:number}>()).results);}return events.sort((a,b)=>a.user_id<b.user_id?-1:a.user_id>b.user_id?1:(a.effective_at-b.effective_at)||(a.id-b.id));},
 async ensureHeader(plan){const {binding,month,snapshotId,observedAt,coverage,activeSeat}=plan;
   await ownerWrite('usage.snapshot-ensure', [binding.id, month, snapshotId, observedAt, coverage.ai, coverage.storage,
     coverage.unreconciledOriginals,activeSeat?.count??null,activeSeat?.asOf??null], binding.id, `usage:${snapshotId}:ensure`);},lockHeader:async(holdingId,month)=>{const binding={id:holdingId};return executeNativeFirst<{refreshed_at:number}>(tx,{sql:await nativeCommercialOwnerRead('projection.snapshot-header-lock'),values:[binding.id,month]});},async meter(plan,row){const {snapshotId}=plan;
   await ownerWrite('usage.meter', [row.holding_id,row.month,row.source_key,row.company_id,row.company_name,
     row.branch_id,row.branch_name,row.meter_kind,row.funding_source,row.pricing_status,
     row.quantity,row.input_tokens,row.output_tokens,row.average_daily_bytes,
     row.active_at_period_end,snapshotId,row.request_status,row.gateway_status,row.provider,
     row.model,row.units_json,row.cost_status,row.verified_cost_satang,
     row.cost_evidence_key,row.cost_reconciled_at,row.active_from,row.active_until,
     row.byte_milliseconds], row.holding_id, `usage:${snapshotId}:meter:${row.source_key}`);},async pruneMeters(plan){const {binding,month,snapshotId}=plan;
   await ownerWrite('usage.meter-prune', [binding.id, month, snapshotId], binding.id, `usage:${snapshotId}:meter-prune`);},async seat(plan,seat){const {binding,month,snapshotId}=plan;
   await ownerWrite('usage.seat', [binding.id,month,seat.userKey,JSON.stringify(seat.intervals),snapshotId], binding.id, `usage:${snapshotId}:seat:${seat.userKey}`);},async pruneSeats(plan){const {binding,month,snapshotId}=plan;
   await ownerWrite('usage.seat-prune', [binding.id,month,snapshotId], binding.id, `usage:${snapshotId}:seat-prune`);},async finish(plan,sourceCount,seatProjection){const {binding,month,snapshotId,observedAt,coverage,activeSeat}=plan,meters={size:sourceCount};
   await ownerWrite('usage.snapshot-finish', [snapshotId, observedAt, meters.size, coverage.ai, coverage.storage,
     seatProjection.coverage,seatProjection.rows.length, coverage.unreconciledOriginals,activeSeat?.count??null,
     activeSeat?.asOf??null,binding.id,month], binding.id, `usage:${snapshotId}:finish`);},
};}
/** Map the owner's camelCase facts to the snake_case row shapes the application
 * consumes. The native client already validated every field; no value is
 * defaulted, coerced or synthesised here. */
type ProjectionRepositoryFacts={snapshots:SnapshotHeader[];sourceRows:MeterRow[];currentSnapshots:Pick<SnapshotHeader,'holding_id'|'active_seat_count'|'active_seat_observed_at'>[]};
function nativeFactsToRepository(facts:ProjectionFacts,current:ProjectionFacts):ProjectionRepositoryFacts {
 const snapshots:SnapshotHeader[]=facts.snapshots.map(row=>({
   holding_id:row.holdingId,ai_coverage:row.aiCoverage as SnapshotHeader['ai_coverage'],
   storage_coverage:row.storageCoverage as SnapshotHeader['storage_coverage'],
   seat_coverage:row.seatCoverage as SnapshotHeader['seat_coverage'],
   seat_source_count:row.seatSourceCount,unreconciled_originals:row.unreconciledOriginals,
   active_seat_count:row.activeSeatCount,active_seat_observed_at:row.activeSeatObservedAt,
 }));
 const sourceRows:MeterRow[]=facts.sourceRows.map(row=>({
   holding_id:row.holdingId,month:row.month,source_key:row.sourceKey,
   company_id:row.companyId,company_name:row.companyName,
   branch_id:row.branchId,branch_name:row.branchName,
   meter_kind:row.meterKind as MeterRow['meter_kind'],
   funding_source:row.fundingSource as MeterRow['funding_source'],
   pricing_status:row.pricingStatus as MeterRow['pricing_status'],
   quantity:row.quantity,input_tokens:row.inputTokens,output_tokens:row.outputTokens,
   average_daily_bytes:row.averageDailyBytes,active_at_period_end:row.activeAtPeriodEnd,
   request_status:row.requestStatus as MeterRow['request_status'],
   gateway_status:row.gatewayStatus as MeterRow['gateway_status'],
   provider:row.provider,model:row.model,units_json:row.unitsJson,
   cost_status:row.costStatus as MeterRow['cost_status'],
   verified_cost_satang:row.verifiedCostSatang,cost_evidence_key:row.costEvidenceKey,
   cost_reconciled_at:row.costReconciledAt,active_from:row.activeFrom,active_until:row.activeUntil,
   byte_milliseconds:row.byteMilliseconds,
 }));
 const currentSnapshots=current.currentSnapshots.map(row=>({
   holding_id:row.holdingId,active_seat_count:row.activeSeatCount,active_seat_observed_at:row.activeSeatObservedAt,
 }));
 return {snapshots,sourceRows,currentSnapshots};
}
function repository(control:SqlDatabase,actors?:ReadonlyMap<string,Lane37Actor>):UsageProjectionRepository{return {async projectionFacts(month,currentMonth){
  const actor=actors?.values().next().value;if(!actor)throw new ApiError(503,'LANE37_ACTOR_REQUIRED','The native Commercial projection read requires the current Holding.');
  const [facts,current]=await Promise.all([readNativeProjectionFacts(actor,month),readNativeProjectionFacts(actor,currentMonth)]);
  return nativeFactsToRepository(facts,current);},seatSummary:(holdingId,month)=>{const actor=actors?.get(holdingId);if(!actor)throw new ApiError(503,'LANE37_ACTOR_REQUIRED','The native Commercial projection read requires the current Holding.');return readControlSeatSummary(control,actor,month);},async history(binding){const source = (await holdingResources(binding.id)).write;
      const [ai, storage, existing] = await Promise.all([
        commercialEarliestAIUsage(source,),
        commercialEarliestOriginal(source,{holdingId:binding.id,holdingSlug:binding.slug}),
        executeNativeAll<{ month: string }>(control,{sql:await nativeCommercialOwnerRead('projection.history-months'),values:[binding.id]}),
      ]);
      return {ai,storage,existing:existing.results};}};}
function application(control:SqlDatabase,actors?:ReadonlyMap<string,Lane37Actor>){return createUsageProjectionApplication({repository:repository(control,actors),transactions:isTransactionalSqlDatabase(control)?{run:action=>control.transaction(tx=>action(transaction(tx)))}:undefined,clock:{now:()=>Date.now()},identifiers:{next:randomUUID},hash:value=>createHash('sha256').update(value).digest('hex'),readHolding:readHoldingUsage});}
export function readPlatformUsageProjection(control:SqlDatabase,bindings:Binding[],month:string,selectedId:string|null=null){
  const selected=selectedId?bindings.filter(binding=>binding.id===selectedId):bindings;
  const actors=new Map(selected.map(binding=>[binding.id,{holdingId:binding.id,holdingSlug:binding.slug}]));
  return application(control,actors).readPlatformUsageProjection(bindings,month,selectedId);}
export function refreshRecentUsageProjections(control:SqlDatabase,bindings:Binding[],now=Date.now()){return application(control).refreshRecentUsageProjections(bindings,now);}
export function bootstrapUsageProjectionHistory(control:SqlDatabase,bindings:Binding[],now=Date.now(),lookbackMonths=24){return application(control).bootstrapUsageProjectionHistory(bindings,now,lookbackMonths);}




