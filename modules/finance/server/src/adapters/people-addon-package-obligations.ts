import 'server-only';
import {nativeFinanceLock} from './native-finance-lock';
import {nativeFinanceReadAll} from './native-finance-read';

import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {assertPeopleAddonPackageObligationSources,peopleAddonSettlementSources as people} from '@erpx/people-payroll-server/public/addon-package-obligations';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
type Fact={kind:string;id:string;version:number;state:string|null;image:unknown;pending:boolean};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockPeopleAddonFinancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);
 await database.batch(await nativeFinanceLock('finance_lock_money_people_share', [], database));sources.set(database,companyId);
}
/** Only actual Payroll sources belong here. Original statutory duties and
 * the three source-bound other liabilities settle against their own accrued
 * account; Contractor batches and Expense claims remain with their owner. */

export async function peopleAddonFinancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error('PEOPLE_ADDON_FINANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED');
 assertPeopleAddonPackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=='finance'||!['people-payroll','people-expenses'].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error('PEOPLE_ADDON_FINANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const factsKind=input.packageId==='people-payroll'?'people_addon_facts_payroll':'people_addon_facts_expenses';
 const facts=(await nativeFinanceReadAll<Fact>(factsKind,[input.companyId],database)).results;
 const evidenceKind=input.packageId==='people-payroll'?'people_addon_evidence_payroll':'people_addon_evidence_expenses';
 const evidence=(await nativeFinanceReadAll(evidenceKind,[input.companyId],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:input.moduleId,observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts,evidence})).digest('hex'),outstanding:facts.filter(fact=>fact.pending).length};
}
