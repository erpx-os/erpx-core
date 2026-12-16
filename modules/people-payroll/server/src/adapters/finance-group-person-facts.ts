import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export function groupReportingPersonNames(database:SqlDatabase,companyId:string,ids:string[]){return nativePeoplePayrollReadAll<{user_id:string;legal_name:string}>('people_payroll_rd_records_request_legal_names_any',[companyId,ids.join(',')],database);}
