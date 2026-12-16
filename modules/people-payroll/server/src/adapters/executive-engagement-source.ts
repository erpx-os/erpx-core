import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export async function executiveEngagementSource(db:SqlDatabase,a:WorkContext) {
  return Boolean((await nativePeoplePayrollReadAll('people_payroll_rd_executive_engagement_source',[a.companyId,a.userId],db)).results[0]);
}
