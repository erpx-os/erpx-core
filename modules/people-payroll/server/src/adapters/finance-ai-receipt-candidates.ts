import {expenseCompanyHistoryScope} from '@erpx/people-payroll-server/public/expense-company-history-scope';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export function financeAiReceiptCandidates(db:SqlDatabase,companyId:string){return (async()=>{const purchase=await expenseCompanyHistoryScope(db,companyId,"e");return (await nativePeoplePayrollReadAll<{id:string}>(purchase==='TRUE'?'people_payroll_rd_finance_ai_receipt_candidates_open':'people_payroll_rd_finance_ai_receipt_candidates_enforced',[companyId],db)).results;})();}
