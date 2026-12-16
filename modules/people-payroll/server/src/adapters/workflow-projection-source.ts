import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {ProjectionSource} from '@erpx/workflow-server/public/job-projector-contract';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
/** Native owner read: the state/version/scope projection per record kind,
 * planned by the People Payroll read registry and executed on the caller's
 * unit with the same single id bind as the retired `.first()` read. */
export function peopleProjectionSource(db:SqlDatabase,kind:'overtime'|'leave'|'payroll',id:string){
  const planned = kind==='overtime' ? 'people_payroll_rd_workflow_projection_overtime' : kind==='leave' ? 'people_payroll_rd_workflow_projection_leave' : 'people_payroll_rd_workflow_projection_payroll';
  return nativePeoplePayrollReadAll<ProjectionSource>(planned,[id],db).then(r=>r.results[0]??null);
}
