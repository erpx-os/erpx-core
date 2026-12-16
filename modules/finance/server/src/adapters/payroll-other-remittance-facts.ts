import {nativeFinanceLockEffect} from './native-finance-read';
import 'server-only';
import {nativeFinanceReadAll,nativeFinanceReadScalarFirst} from './native-finance-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {payrollOtherRemittanceTables,type PayrollOtherSource} from '@erpx/people-payroll-server/public/payroll-other-remittance-read-sources';
export const payrollOtherBankMarker='__payrollOtherLiabilityBankEvidence';
export type NativeRow=Record<string,unknown>;
export function payrollOtherFinanceLeases(database:SqlDatabase,write:boolean){return [nativeFinanceLockEffect('finance_lock_payroll_other_charts_share',[],database),nativeFinanceLockEffect(write?'finance_lock_payroll_other_evidence_sre':'finance_lock_payroll_other_evidence_share',[],database),nativeFinanceLockEffect('finance_lock_payroll_other_settings_share',[],database)];}
const nativeRows=async(database:SqlDatabase,kind:string,args:(string|number|null)[]) =>(await nativeFinanceReadAll<{image:string}>(kind,args,database)).results.map(row=>JSON.parse(row.image) as NativeRow);
export async function payrollOtherFinanceState(database:SqlDatabase,companyId:string,source:PayrollOtherSource){
 const journal=await nativeFinanceReadScalarFirst<string>('finance_rd_payroll_other_journal_image', [source.journalId,companyId,source.run.id,source.run.currency], database, 'image');
 if(!journal)throw new ApiError(409,'PAYROLL_POSTING_MISSING','Use the original posted Payroll accrual journal.');const header=JSON.parse(journal) as NativeRow;
 const [lines,charts,accounts,periods,money,scales,rates,rules,mappings,remittances,evidence]=await Promise.all([
  (await nativeFinanceReadAll<{image:string}>('finance_rd_payroll_journal_line_image',[source.journalId],database)).results.map(row=>JSON.parse(row.image) as NativeRow),
  nativeRows(database,'finance_rd_payroll_other_charts',[String(header.chart_id),companyId]),
  nativeRows(database,'finance_rd_payroll_other_accounts',[String(header.chart_id),companyId]),
  nativeRows(database,'finance_rd_payroll_other_periods',[companyId]),
  nativeRows(database,'finance_rd_payroll_other_money',[companyId]),
  nativeRows(database,'finance_rd_payroll_other_scales',[companyId]),
  nativeRows(database,'finance_rd_payroll_other_rates',[companyId]),
  nativeRows(database,'finance_rd_payroll_other_rules',[companyId]),
  nativeRows(database,'finance_rd_payroll_other_mappings',[companyId]),
  nativeRows(database,'finance_rd_payroll_other_remittances',[companyId,source.run.id]),
  nativeFinanceReadAll<{command_id:string;actor_id:string;request_hash:string;result_json:string;authority_json:string;statement:string;movement:string;ignored_receipts:string|null}>('finance_rd_payroll_other_bank_evidence', [companyId,source.run.id], database),
 ]);
 const references={charts,accounts,periods,money,scales,rates,rules,mappings};
 return {header,lines,accrualImage:JSON.stringify([header,lines]),references,referenceImage:JSON.stringify(references),remittances,evidence:evidence.results};
}
export type PayrollOtherFinanceState=Awaited<ReturnType<typeof payrollOtherFinanceState>>;
export function payrollOtherReferencesUnchanged(before:PayrollOtherFinanceState,after:PayrollOtherFinanceState,bankPromotion?:string){
 const original=structuredClone(before.references),current=structuredClone(after.references);if(bankPromotion){const left=original.accounts.find(row=>row.id===bankPromotion),right=current.accounts.find(row=>row.id===bankPromotion);if(left&&right&&left.control_kind==='none'&&right.control_kind==='bank'&&Number(right.version)===Number(left.version)+1&&Number(right.is_control)===1){for(const field of ['control_kind','is_control','version','updated_at']){delete left[field];delete right[field];}}}return JSON.stringify(original)===JSON.stringify(current);
}
export async function payrollOtherJournalImage(database:SqlDatabase,companyId:string,id:string){return {journal:await nativeFinanceReadScalarFirst<string>('finance_rd_payroll_other_journal',[id,companyId],database,'image'),lines:(await nativeFinanceReadAll<{image:string}>('finance_rd_payroll_journal_line_image',[id],database)).results};}
