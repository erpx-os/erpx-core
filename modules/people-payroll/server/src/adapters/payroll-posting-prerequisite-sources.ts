import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePpLock} from './native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';

type Group={id:string;name:string;currency:string;status:'draft'|'active'|'archived';source:string};
/** Named Finance setup composes these original Payroll facts in its actual
 * Holding unit. The full rows remain private to source/finality comparisons. */
export function payrollPostingPrerequisiteSourceLocks(database:SqlDatabase){
 return [nativePpLock('pp_lock_table_payroll_posting_prerequisites',[]).withContext({db:database})];
}
export async function payrollPostingPrerequisiteSources(database:SqlDatabase,companyId:string){
 const [groups,mappings]=await Promise.all([
  nativePeoplePayrollReadAll<Group>('people_payroll_rd_payroll_posting_group',[companyId],database),
  nativePeoplePayrollReadAll<{id:string;source:string}>('people_payroll_rd_payroll_posting_mapping',[companyId],database),
 ]);
 return {groups:groups.results,image:JSON.stringify([groups.results.map(row=>row.source),mappings.results.map(row=>row.source)])};
}
