import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {PP_LOCK_TABLE_EXPENSE_RECORD, ppLockRows} from './pp-lock-tail-r68-native';
import { PP_RD21_CLOCK_NOW_MS_SQL } from './pp-read-tail-r21-sources';
import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {readPurchasedAccess} from '@erpx/commercial-server/public/purchase-command-boundary';
import {peoplePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {purchasedCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import {expenseCurrentAuthorityImage} from '@erpx/people-payroll-server/adapters/expense-purchases';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {companyPurchaseReadLocks,checkPurchasedCapability} from '@erpx/commercial-server/public/purchase-command-boundary';
import {isTransactionalSqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {expenseAuthoritySnapshot} from '@erpx/people-payroll-server/adapters/expense-routing';
/** Closed source IDs resolve only actual claims or their own payment drafts.
 * No physical HR payment table or generic People label supplies this source. */
function actual(id:string,company:string){return `SELECT claim.* FROM finance_expenses claim WHERE claim.company_id=${company} AND (claim.id=${id} OR EXISTS(SELECT 1 FROM expense_payment_drafts payment WHERE payment.id=${id} AND payment.expense_id=claim.id AND payment.company_id=claim.company_id))`;}
export async function expenseSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:'records'|'staff'|'inbox'){
 const mode=await peoplePackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'people.expenses'});return {where:'TRUE',args:[] as unknown[]};}
 const id=surface==='records'?'workspace_records.id':surface==='staff'?'staff_notifications.record_id':'e.source_id',company=surface==='records'?'workspace_records.company_id':surface==='staff'?'staff_notifications.company_id':'e.company_id';
 const unit=surface==='records'?recordReadUnits.get(database):undefined,recordScope=surface==='records'?{where:unit?.actor===recordActor(actor)&&unit.companyId===actor.companyId?'workspace_records.id IN(SELECT value FROM erpx_json_each(?))':'FALSE',args:unit?.actor===recordActor(actor)&&unit.companyId===actor.companyId?[JSON.stringify(unit.ids)]:[]}: {where:'TRUE',args:[]};
 const current=currentAssignmentReadScope(actor,'workforce_actor_scope'),purchase=purchasedCapabilityPredicate('expense_source.company_id','people.expenses','history','expense_source_clock.now_ms');
 return {where:`(NOT EXISTS(${actual(id,company)}) OR EXISTS(WITH expense_source_clock AS MATERIALIZED${PP_RD21_CLOCK_NOW_MS_SQL} SELECT 1 FROM (${actual(id,company)}) expense_source CROSS JOIN expense_source_clock CROSS JOIN LATERAL(SELECT expense_source.company_id,expense_source.branch_id,expense_source.department_id) workforce_actor_scope WHERE ${purchase} AND ${current.where} AND ${recordScope.where}))`,args:[...current.args,...recordScope.args]};
}
/** The native current-reviewer policy is asynchronous. Its permitted IDs are
 * usable ONLY while this same owner unit still holds all native source leases;
 * the callback executes the before-limit SQL before those leases are released. */
type RecordReadUnit={actor:string;companyId:string;ids:readonly string[]};
const recordReadUnits=new WeakMap<SqlDatabase,RecordReadUnit>();
const recordActor=(actor:WorkContext)=>JSON.stringify(actor);

type RecordCandidate={record_id:string;expense_id:string;image:string};
export async function withExpenseWorkspaceRecordRead<Result>(database:SqlDatabase,actor:WorkContext|undefined,run:(database:SqlDatabase)=>Promise<Result>):Promise<Result>{
 const mode=await peoplePackageEnforcementMode();if(!actor||mode!=='enforced')return run(database);
 const inherited=recordReadUnits.get(database);if(inherited){if(inherited.actor!==recordActor(actor))throw new ApiError(503,'EXPENSE_TRANSACTION_REQUIRED','The record read belongs to its original Expense actor.');return run(database);}
 // This is query-shape preflight, never authority. If there is no current
 // Expense record the ordinary path stays unchanged; the SQL scope still
 // denies a newly appearing actual Expense source without an owned witness.
 if(!await nativePeoplePayrollReadAll('people_payroll_rd_expense_record_preflight',[actor.companyId],database).then(result=>result.results[0]??null))return run(database);
 const owner=(await holdingResources(actor.holdingId)).write;
 if(!isTransactionalSqlDatabase(owner)||database!==owner)throw new ApiError(503,'EXPENSE_TRANSACTION_REQUIRED','Expense record visibility requires its complete Holding read transaction.');
 return owner.transaction(async transaction=>{
  await lockPackageSettlementSources(transaction);
  // Original disabled writers are receipt-first. Take their receipt fence
  // before native records/approval sources, with no SHARE-to-writer upgrade.
  await ppLockRows(PP_LOCK_TABLE_EXPENSE_RECORD, [], transaction, actor.companyId);
  await lockQueuedCommandAuthority(transaction);
  await transaction.batch(companyPurchaseReadLocks(transaction,actor.companyId).slice(1));
  const actorImage=recordActor(actor),readCandidates=()=>nativePeoplePayrollReadAll<RecordCandidate>('people_payroll_rd_expense_record_candidates',[actor.companyId],transaction);
  const access=await readPurchasedAccess(transaction,mode,{companyId:actor.companyId,capability:'people.expenses'});
  const authorityImage=access.history?await expenseCurrentAuthorityImage(transaction,actor):null,routingAuthority=access.history?await expenseAuthoritySnapshot(transaction,actor.companyId):null;
  const {expenseVisibleRecordIds}=await import('@erpx/people-payroll-server/public/expense-read'),initial=(await readCandidates()).results,expenseIds=[...new Set(initial.map(row=>row.expense_id))];
  const visible=access.history?await expenseVisibleRecordIds(transaction,actor,expenseIds):new Set<string>();
  const permitted=initial.filter(row=>visible.has(row.expense_id)).map(row=>row.record_id),sourceImage=JSON.stringify((await readCandidates()).results);
  recordReadUnits.set(transaction,{actor:actorImage,companyId:actor.companyId,ids:permitted});
  try{
   const result=await run(transaction);
   await flushFinanceDeferredEffects(transaction);
   if(recordActor(actor)!==actorImage||authorityImage!==null&&await expenseCurrentAuthorityImage(transaction,actor)!==authorityImage)throw new ApiError(403,'EXPENSE_ACCESS_CHANGED','The original Expense record reader changed.');
   if(routingAuthority&&!await nativePeoplePayrollReadAll<{unchanged:boolean}>('people_payroll_rd_expense_record_authority_probe',[...routingAuthority.args],transaction).then(result=>result.results[0]?.unchanged??null))throw new ApiError(403,'EXPENSE_ACCESS_CHANGED','The native Expense routing authority changed.');
   if(JSON.stringify((await readCandidates()).results)!==sourceImage)throw new ApiError(409,'EXPENSE_RECORD_SOURCE_CHANGED','The native Expense record source changed before the read completed.');
   const currentVisible=access.history?await expenseVisibleRecordIds(transaction,actor,expenseIds,true):new Set<string>();
   if(JSON.stringify([...currentVisible].sort())!==JSON.stringify([...visible].sort()))throw new ApiError(409,'EXPENSE_RECORD_SOURCE_CHANGED','The original Expense visibility changed before the read completed.');
   if(access.history)await checkPurchasedCapability(transaction,mode,{companyId:actor.companyId,capability:'people.expenses',purpose:'history'});
   return result;
  }finally{recordReadUnits.delete(transaction);}
 });
}
