import { PP_LOCK_TABLE_RECEIPTS_READ, ppLockRows } from './pp-lock-tail-r68-native';
import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {lockPerformanceFilePackageObligationSources,performanceFilePackageObligationFacts} from '@erpx/files-server/public/performance-package-obligation-sources';
import {performanceSourceReadLocks,performanceSourceImage} from '@erpx/people-payroll-server/adapters/performance-purchases';
import {performanceCompensationMoneySourceReadLocks} from '@erpx/finance-server/public/performance-compensation-sources';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
const sources=new WeakMap<SqlDatabase,string>();
export async function lockPerformancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);await database.batch([...performanceSourceReadLocks(database),...performanceCompensationMoneySourceReadLocks(database)]);await ppLockRows(PP_LOCK_TABLE_RECEIPTS_READ, [], database, companyId);await lockPerformanceFilePackageObligationSources(owner,lock);sources.set(database,companyId);
}
/** Evaluation owns the actual compensation revision handoff. Once independently
 * approved, standing employment/pay is retained property, not an endless duty
 * to buy Evaluation. No Benefit election, Finance posting or generic Work
 * projection is substituted for these native sources. */
export async function performancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error('PERFORMANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED');
 if(input.packageId!=='people-performance'||input.packageVersion!==1||input.moduleId!=='people_payroll'||!Number.isSafeInteger(input.now)||input.now<0)throw Error('PERFORMANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const facts=(await nativePeoplePayrollReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>('people_payroll_rd_performance_obligations',[input.companyId],database)).results;
 const files=await performanceFilePackageObligationFacts(owner,database,input.companyId),source=await performanceSourceImage(database,input.companyId),receipts=(await nativePeoplePayrollReadAll<{image:string}>('people_payroll_rd_performance_receipts',[input.companyId],database)).results;
 const missingFileTargets=files.filter(file=>!facts.some(fact=>fact.kind==='assessment'&&fact.id===file.target_id));
 return {companyId:input.companyId,packageId:input.packageId,moduleId:input.moduleId,observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts,files,source,receipts})).digest('hex'),outstanding:facts.filter(fact=>fact.pending).length+files.filter(file=>file.pending).length+missingFileTargets.length};
}
