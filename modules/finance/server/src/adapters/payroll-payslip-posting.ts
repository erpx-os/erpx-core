import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceReadFirst} from './native-finance-read';
export function postingSource(database:SqlDatabase){return {posting(runId:string,companyId:string,expectedVersion:number){return nativeFinanceReadFirst<{journal_id:string;version:number}>('finance_rd_payroll_payslip_posting',[runId,companyId,expectedVersion],database);}};}
