import {commercialSeatCutoffDependency} from '@erpx/people-payroll-server/public/commercial-seat-cutoff';
import {commercialSeatAccounts} from '@erpx/identity-access-server/public/commercial-seat-facts';
import {commercialSeatCandidates} from '@erpx/identity-access-server/public/commercial-seat-facts';
import 'server-only';
import {monthBounds} from '@erpx/billing-ui/lib/billing';
import {readNativeSeatHistory,readNativeSeatSummary,type Lane37Actor,type SeatSummaryFacts} from './native-lane-37/client';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {createSeatMeterApplication,type SeatMeterRepository} from '@erpx/commercial-server/application/seats';
import type {AssignmentEvent,MemberEvent,RoleEvent} from '@erpx/commercial-server/domain/seats';
/**
 * Native lane 37 owns the four seat-history statements, their typed
 * projection and the derived Holding meter, plus (read-tail r2) the
 * seat-summary pair: those two reads carry no caller transaction, fence or
 * row lock, so the owner executes them and this reader only transports the
 * validated facts. The retained TypeScript derivation is used only by the
 * application-level repository path and emits no SQL; the live reader
 * below fails closed without a local query.
 */
function repository(db:SqlDatabase,control:SqlDatabase,actor?:Lane37Actor):SeatMeterRepository{const summaries=new Map<string,Promise<SeatSummaryFacts>>();const summary=(month:string)=>{let pending=summaries.get(month);if(!pending){pending=readNativeSeatSummary(actor!,month);summaries.set(month,pending);}return pending;};return {
 async history(start,end){const [native,cutoffs]=await Promise.all([
    readNativeSeatHistory(actor!,start,end,false),
    commercialSeatCutoffDependency(db,start,end),
  ]);
  const r=native.rows;
  return {historyStartedAt:r.historyStartedAt,
    assignments:r.assignments.map(row=>({event_id:row.eventId,assignment_id:row.assignmentId,captured_at:row.capturedAt,present:row.present,state_json:row.stateJson})) as AssignmentEvent[],
    members:r.members.map(row=>({event_id:row.eventId,company_id:row.companyId,user_id:row.userId,captured_at:row.capturedAt,present:row.present,state_json:row.stateJson})) as MemberEvent[],
    roles:r.roles.map(row=>({event_id:row.eventId,company_id:row.companyId,role_id:row.roleId,captured_at:row.capturedAt,present:row.present,state_json:row.stateJson})) as RoleEvent[],
    hasCutoffDependency:cutoffs?.dependency??true};},async activeCandidates(asOf){const holding=db;const candidates=(await commercialSeatCandidates(holding,asOf)).results;
   return candidates;},async accounts(ids){const rows=(await commercialSeatAccounts(control,ids)).results;
    return rows;},async snapshot(holdingId,month){if(holdingId!==actor!.holdingId)throw new Error('LANE37_ACTOR_REQUIRED');const facts=await summary(month);return facts.snapshot?{snapshot_id:facts.snapshot.snapshotId,seat_coverage:facts.snapshot.seatCoverage,seat_source_count:facts.snapshot.seatSourceCount}:null;},async summaryRows(holdingId,month){if(holdingId!==actor!.holdingId)throw new Error('LANE37_ACTOR_REQUIRED');const facts=await summary(month);return facts.rows.map(row=>({intervals_json:row.intervalsJson,snapshot_id:row.snapshotId}));}};}
export async function readHoldingSeatIntervals(db:SqlDatabase,actor:Lane37Actor,month:string){const {start,end}=monthBounds(month);if(end>Date.now())return {coverage:'unavailable' as const,users:[]};
  const cutoffs=await commercialSeatCutoffDependency(db,start,end);
  const {meter}=await readNativeSeatHistory(actor,start,end,cutoffs?.dependency??true);
  return meter;}
export function readActiveHoldingSeatCount(holding:SqlDatabase,control:SqlDatabase,asOf=Date.now()){return createSeatMeterApplication(repository(holding,control),{now:()=>Date.now()}).readActiveHoldingSeatCount(asOf);}
export function readControlSeatSummary(control:SqlDatabase,actor:Lane37Actor,month:string){return createSeatMeterApplication(repository(control,control,actor),{now:()=>Date.now()}).readControlSeatSummary(actor.holdingId,month);}
