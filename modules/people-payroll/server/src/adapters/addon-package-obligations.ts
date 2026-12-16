import { nativePeoplePayrollReadAll} from './native-people-payroll-read';
import { PP_LOCK_TABLE_PAYROLL_ADDON, ppLockRows } from './pp-lock-tail-r68-native';
import { PP_RD20_PAYROLL_RUNS_SQL, PP_RD20_PAYROLL_POSTINGS_SQL, PP_RD20_STATUTORY_REMITTANCES_SQL, PP_RD20_PAYROLL_ITEMS_SQL, PP_RD20_PAYMENT_BATCHES_SQL, PP_RD20_PAYMENT_BATCH_ITEMS_SQL, PP_RD20_PAYROLL_PAYMENT_SETTLEMENTS_SQL, PP_RD20_PAYROLL_RECOVERIES_SQL, PP_RD20_PAYROLL_ADVANCES_SQL, PP_RD20_PAYROLL_ADVANCE_REPAYMENTS_SQL } from './pp-read-tail-r20-sources';
import {finalPayCancellationTerminalSourceReadLocks} from '@erpx/people-payroll-server/adapters/final-pay-cancellation-terminal-sources';
import 'server-only';
import {expensePaymentCancellations} from '@erpx/people-payroll-server/adapters/expense-payment-cancellation-sources';
import {createHash} from 'node:crypto';
import {recordAttachmentVersionSourceReadLocks} from '@erpx/files-server/public/record-version-receipts';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';

type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
type Fact={kind:string;id:string;version:number;state:string|null;image:unknown;pending:boolean};
const sources=new WeakMap<SqlDatabase,string>();
/** These are native addon owners, not the base People directory, Workforce,
 * Evaluation, Benefits plans or contractor payment batches. The settlement
 * wrapper holds its package fence before these absent-row/source fences. */
export async function lockPeopleAddonPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);
 await finalPayCancellationTerminalSourceReadLocks(database);
 await ppLockRows(PP_LOCK_TABLE_PAYROLL_ADDON, [], database, companyId);
 await database.batch(recordAttachmentVersionSourceReadLocks(database));sources.set(database,companyId);
}
export function assertPeopleAddonPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){
 owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error('PEOPLE_ADDON_PACKAGE_OBLIGATION_SOURCE_REQUIRED');
}
export const peopleAddonSettlementSources={
 expensePaymentCancellations,
 runs:PP_RD20_PAYROLL_RUNS_SQL,items:PP_RD20_PAYROLL_ITEMS_SQL,postings:PP_RD20_PAYROLL_POSTINGS_SQL,
 batches:PP_RD20_PAYMENT_BATCHES_SQL,batchItems:PP_RD20_PAYMENT_BATCH_ITEMS_SQL,
 settlements:PP_RD20_PAYROLL_PAYMENT_SETTLEMENTS_SQL,remittances:PP_RD20_STATUTORY_REMITTANCES_SQL,
 recoveries:PP_RD20_PAYROLL_RECOVERIES_SQL,advances:PP_RD20_PAYROLL_ADVANCES_SQL,repayments:PP_RD20_PAYROLL_ADVANCE_REPAYMENTS_SQL,
} as const;

/** Child evidence contributes to the revision without inventing a duty for
 * every standing worker or every unrelated Benefit election. */
export async function peopleAddonPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertPeopleAddonPackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=='people_payroll'||!['people-payroll','people-expenses'].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error('PEOPLE_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const payroll=input.packageId==='people-payroll';
 const facts=(await nativePeoplePayrollReadAll<Fact>(payroll?'people_payroll_rd_addon_facts_payroll':'people_payroll_rd_addon_facts_expense',[input.companyId],database)).results;
 const receipts=(await nativePeoplePayrollReadAll<{image:string}>(payroll?'people_payroll_rd_addon_receipts_payroll':'people_payroll_rd_addon_receipts_expense',[input.companyId],database)).results;
 const evidence=(await nativePeoplePayrollReadAll(payroll?'people_payroll_rd_addon_evidence_payroll':'people_payroll_rd_addon_evidence_expense',payroll?Array(10).fill(input.companyId):[input.companyId],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:input.moduleId,observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts,receipts,evidence})).digest('hex'),outstanding:facts.filter(fact=>fact.pending).length};
}
