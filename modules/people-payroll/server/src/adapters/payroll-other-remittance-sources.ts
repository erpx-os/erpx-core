import { PP_RD20_PAYROLL_RUNS_SQL, PP_RD20_PAYROLL_POSTINGS_SQL, PP_RD20_STATUTORY_REMITTANCES_SQL } from './pp-read-tail-r20-sources';
import 'server-only';
import {createHash} from 'node:crypto';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {nativePpLock} from './native-people-payroll-command';
type PayrollOtherRun={id:string;company_id:string;version:number;currency:string;period_end:string;status:string;created_by:string;approved_by:string;posted_by:string};
export type PayrollOtherSource={run:PayrollOtherRun;journalId:string;postingCommandId:string;image:string;identity:string};
export const payrollOtherRemittanceTables={runs:PP_RD20_PAYROLL_RUNS_SQL,postings:PP_RD20_PAYROLL_POSTINGS_SQL,remittances:PP_RD20_STATUTORY_REMITTANCES_SQL} as const;
export function payrollOtherSourceLeases(database:SqlDatabase,write:boolean){return [nativePpLock(write?'pp_lock_payroll_other_sre':'pp_lock_payroll_other_share',[]).withContext({db:database})];}
export async function payrollOtherSource(database:SqlDatabase,companyId:string,runId:string):Promise<PayrollOtherSource>{
 const source=await nativePeoplePayrollReadAll<{run:string;journal_id:string;posting:string;receipt:string}>('people_payroll_rd_payroll_other_source',[runId,companyId],database);
 if(source.results.length!==1)throw new ApiError(409,'PAYROLL_POSTING_MISSING','Use the original independently approved and posted Payroll accrual.');
 const row=source.results[0]!,run=JSON.parse(row.run) as PayrollOtherRun;
 const items=(await nativePeoplePayrollReadAll<{image:string}>('people_payroll_rd_payroll_other_items',[runId],database)).results;
 return {run,journalId:row.journal_id,postingCommandId:String(JSON.parse(row.receipt).command_id),image:JSON.stringify([row,items]),identity:createHash('sha256').update(JSON.stringify([companyId,runId,row.journal_id,row.posting,row.receipt])).digest('hex')};
}
/** Owner-native Payroll-other schema probe. SQL is planned by the People Payroll
 * native read port (`RD_PAYROLL_OTHER_SCHEMA_AVAILABLE`) and executed on the
 * caller's open unit; this module carries no SQL for this read. */
export async function payrollOtherSchemaAvailable(database:SqlDatabase){
 const result=await nativePeoplePayrollReadAll('people_payroll_rd_payroll_other_schema_available',[],database);
 return Boolean(result.results[0]);
}
