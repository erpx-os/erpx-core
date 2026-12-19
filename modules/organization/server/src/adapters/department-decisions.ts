import "server-only";
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {approvalView} from '@erpx/workflow-server/public/approval-planning';
import {nativeEmployeeRequestAct} from '@erpx/records-server/public/native-employee-requests';
import {departmentOverrideReceiptOperation,departmentOverridePendingApprovals} from '@erpx/workflow-server/public/department-override-facts';
import {departmentOverrideRecordVersion,departmentOverrideApproverName,departmentOverrideOvertimeState} from '@erpx/people-payroll-server/public/department-override-facts';
import {departmentOverridePendingRequests} from '@erpx/records-server/public/department-override-facts';
import {nativeEmployeeRequestOverride,type NativeOverrideRequest} from '@erpx/records-server/public/native-employee-requests';
import {transitionExpense} from '@erpx/people-payroll-server/public/expenses';
import {nativeLeaveOverrideDecision} from './native-leave-decision';
import {commandOvertime} from '@erpx/people-payroll-server/public/overtime';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {createDepartmentOverrideApplication,type DepartmentOverridePorts,type EmployeeRequest} from '@erpx/organization-server/application/department-decisions';
import type {DepartmentOverrideKind} from '@erpx/organization-server/domain/department-decisions';
function employeeRequest(row: NativeOverrideRequest): EmployeeRequest {
    const kind = row.kind;
    if (kind === 'service' || kind === 'equipment' || kind === 'purchase') return {...row, kind};
    throw new ApiError(503,'RECORDS_OVERRIDE_READ_RESPONSE_INVALID','The native Records employee-request override read returned an invalid request kind.');
}
function application(actor:WorkContext){let resource:Promise<SqlDatabase>|null=null;const database=()=>resource??=holdingResources(actor.holdingId).then(x=>x.write);const ports:DepartmentOverridePorts<unknown>={request:async(id)=>{try{const {request}=await nativeEmployeeRequestOverride(actor.companyId,id,{userId:actor.userId,assignmentId:actor.assignmentId});return employeeRequest(request);}catch(error){if(error instanceof ApiError&&error.status===404)return null;throw error;}},canOverrideRequest:async(row)=>{const {canOverride}=await nativeEmployeeRequestOverride(actor.companyId,row.id,{userId:actor.userId,assignmentId:actor.assignmentId});return canOverride;},approverName:async(id)=>departmentOverrideApproverName(await database(),actor.companyId,id),approval:async(kind,id)=>approvalView(await database(),kind,id,actor),recordVersion:async(kind,id)=>departmentOverrideRecordVersion(await database(),actor.companyId,kind,id),receiptOperation:async(key)=>departmentOverrideReceiptOperation(await database(),key),overtimeState:async(id)=>departmentOverrideOvertimeState(await database(),actor.companyId,id),
 decideExpense:async(input,key)=>transitionExpense(actor,input.id,input.outcome,{expectedVersion:input.expectedVersion,reason:input.reason,override:true},key),
 decideLeave:async(input,key,context)=>nativeLeaveOverrideDecision(context.actor,context.cookie,{id:input.id,outcome:input.outcome,expectedVersion:input.expectedVersion,reason:input.reason},key),
 decideOvertime:async(input,action,key)=>commandOvertime(actor,input.id,{action,expectedVersion:input.expectedVersion,note:input.reason,override:true,attachmentSetIds:[]},key),requestAct:async(context,id,input,key)=>nativeEmployeeRequestAct(context.actor,id,input,key,context.cookie),pending:async()=>departmentOverridePendingApprovals(await database(),actor.companyId),pendingRequests:async()=>departmentOverridePendingRequests(await database(),actor.companyId,{userId:actor.userId,assignmentId:actor.assignmentId,branchId:actor.branchId,departmentId:actor.departmentId})};return createDepartmentOverrideApplication(ports);}
async function invoke<T>(call:()=>Promise<T>):Promise<T>{try{return await call();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export const departmentOverrideDetail=(a:WorkContext,kind:DepartmentOverrideKind,id:string)=>invoke(()=>application(a).detail(kind,id));
export const decideDepartmentOverride=(a:WorkContext,raw:unknown,key:string,cookie:string|null=null)=>invoke(()=>application(a).decide(raw,key,{actor:a,cookie}));
export const departmentOverrideWork=(a:WorkContext)=>invoke(()=>application(a).work());
