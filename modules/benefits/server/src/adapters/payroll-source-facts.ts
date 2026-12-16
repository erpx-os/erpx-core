import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeBenefitGuard} from "@erpx/benefits-server/adapters/native-benefit-read";
import {benefitPayrollInputs} from './native-lane-32/client';
export function payrollBenefitSources(database:SqlDatabase){return {
readSourceBlockersBenefits(engagementId:string,currency:string,period_end:string,period_start:string,companyId?:string){return benefitPayrollInputs(database,{engagementId,currency,periodEnd:period_end,periodStart:period_start},companyId);},
guard29(key:string,value:string,engagement_id:string,currency:string,period_end:string,period_start:string,length:number){return nativeBenefitGuard(database,"benefits_guard_payroll_input_count",key,value,[engagement_id,currency,period_end,period_start,length]);},
guard30(key:string,value:string,id:string,engagement_id:string,employee_deduction_minor:number,employer_cost_minor:number){return nativeBenefitGuard(database,"benefits_guard_payroll_input_row",key,value,[id,engagement_id,employee_deduction_minor,employer_cost_minor]);}};}
