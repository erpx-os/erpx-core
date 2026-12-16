import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {paymentBatches,paymentBatchBySource} from './native-lane-9/flow-routing-client';
/** Owner-native flow-routing legal-name reads. SQL is planned by the People Payroll
 * native read port (`RD_FLOW_ROUTING_PERSON_LEGAL_NAME`) and executed on the caller's
 * open unit; this module carries no SQL for the two deduped reads. */
export function createFlowRoutingSourceRepository(database:SqlDatabase){const legalName=(companyId:string,userId:string)=>nativePeoplePayrollReadAll<{legal_name:string}>('people_payroll_rd_flow_routing_person_legal_name',[companyId,userId],database).then(r=>r.results[0]??null);return {/** Native lane 9: the two Company-scoped statements, projection and response
 * shape are owned by the Rust axum/sqlx service; this adapter only transports
 * the bounded rows and fails closed when the native runtime is unavailable. */
readWorkflowPaymentBatches(companyId:string){return paymentBatches(database,companyId);},
readDefinitionsPaymentBatch(company_id:string,id:string | number | null){return paymentBatchBySource(database,company_id,id);},
/** Native owner read: the active-staff flow people roster is planned by the
 * People Payroll read registry (`RD_WORKFLOW_FLOW_ROUTING_PEOPLE`) and run on
 * the caller's unit with the same Company/clock binds as the retired read. */
readReadFlowPeople(companyId:string,now:number,now2:number){return nativePeoplePayrollReadAll<{user_id:string;legal_name:string;department_id:string|null;team_name:string|null}>('people_payroll_rd_workflow_flow_routing_people',[companyId,now,now2],database);},
readPrepareFlowCommandPerson(companyId:string,userId:string){return legalName(companyId,userId);},
readAssignFlowPrimaryAdministrator(companyId:string,userId:string){return legalName(companyId,userId);}};}
