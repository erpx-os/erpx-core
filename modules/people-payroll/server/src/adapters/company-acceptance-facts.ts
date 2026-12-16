import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export function companyAcceptanceFacts(db:SqlDatabase){return {
async incompletePlacement(companyId:string){return nativePeoplePayrollReadAll<{ count: number }>('people_payroll_rd_company_acceptance_incomplete_placement',[companyId],db).then(result=>result.results[0]??null);}
};}
