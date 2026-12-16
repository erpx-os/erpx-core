import { workforcePurchaseControls, withWorkforcePurchasedRead } from "@erpx/people-payroll-server/adapters/workforce-purchases";

import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";

import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";

import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {peopleRequestRoute} from '@erpx/organization-server/public/department-authority-reads';

import { approvalView } from '@erpx/workflow-server/public/approval-planning';

import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { type LeaveRequest } from '@erpx/people-payroll-server/domain/leave';

import{createLeaveRead,type LeaveReadPorts}from '@erpx/people-payroll-server/application/leave';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export function nativeLeaveReadRepository(database:SqlDatabase):LeaveReadPorts<SqlStatement>['repository']{return{readGetLeaveLegacy(id: string, companyId: string) {
            return nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_leave_request_legacy', [id, companyId], database).then(result => result.results[0] ?? null);
        },readGetLeaveRow(id: string, companyId: string, userId: string, userId2: string, userId3: string, assignmentId: string, userId4: string, assignmentId2: string, evidenceReader: boolean) {
            return nativePeoplePayrollReadAll<Omit<LeaveRequest, "approval" | "permittedActions">>('people_payroll_rd_leave_request_row', [id, companyId, userId, userId2, userId3, assignmentId, userId4, assignmentId2, evidenceReader], database).then(result => result.results[0] ?? null);
        }};}
function application(provided?:SqlDatabase){let database=provided!;return createLeaveRead({prepare:async holding=>{if(!provided)database=(await holdingResources(holding)).write;},repository:{readGetLeaveLegacy:(...args)=>nativeLeaveReadRepository(database).readGetLeaveLegacy(...args),readGetLeaveRow:(...args)=>nativeLeaveReadRepository(database).readGetLeaveRow(...args)},approvalView:(...args)=>fromNative(()=>approvalView(database,...args)),peopleRequestRoute:(...args)=>fromNative(()=>peopleRequestRoute(database,...args))});}
async function fromNative<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof ApiError)
        throw new BusinessRuleError(error.status, error.code, error.message);
    throw error;
} }
async function invoke<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
export async function getLeave(holdingId: string, id: string, context: WorkContext, provided?: SqlDatabase) { return withWorkforcePurchasedRead(context,async tx=>{const data=await invoke(() => application(tx).getLeave(holdingId,id,context)),purchase=await workforcePurchaseControls(context,tx);return {...data,...(purchase?{purchase}:{})};},provided); }
