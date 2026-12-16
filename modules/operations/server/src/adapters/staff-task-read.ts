import{approvalView,taskRoute}from '@erpx/workflow-server/public/approval-planning';
import type{TaskWorkState}from '@erpx/operations-server/domain/staff-tasks';
import{projectTaskWorkState}from '@erpx/projects-server/public/task-purchases';
import{workTaskWorkState}from '@erpx/operations-server/adapters/work-task-purchases';
import{canAttachTask as pureCanAttachTask}from '@erpx/operations-server/domain/staff-tasks';
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import {readablePost} from '@erpx/collaboration-server/public/social-source';


import { type StaffActor } from "@erpx/operations-server/public/staff-policy";

import { ApiError as NativeApiError } from '@erpx/platform-runtime-server/public/http';
import { type TaskRow } from '@erpx/operations-server/domain/staff-tasks';

import { BusinessRuleError } from '@erpx/platform-shared-server/index';

import { projectTaskPurchaseAccess, projectTaskReadScope } from '@erpx/projects-server/public/task-purchases';
import { workTaskPurchaseAccess, workTaskReadScope } from '@erpx/operations-server/adapters/work-task-purchases';
import{createStaffTaskRead,type StaffTaskReadPorts}from '@erpx/operations-server/application/staff-tasks';
import {nativeOperationsGuard,nativeOperationsFragmentReadSql} from './native-operations-read';
import {executeNativeAll} from '@erpx/platform-runtime-server/public/native-plan';
import {engineeringVerificationContext} from '@erpx/platform-administration-server/public/engineering-verification';
/** Fragment gate for the task row read: the Rust template owns the fixed
 *  row/access bytes and the composed `(project) AND (work)` scope
 *  fragment is spliced verbatim (census-verified byte-identical across all
 *  scope-producer shapes; the project fragment carries no placeholders, so
 *  fragment `?` count == workReadArgs length is the exact invariant).
 *  Production/engineering scheduled forms, empty or unsafe (`;`) fragments,
 *  and placeholder/bind mismatches keep the retained prepare below. */
function staffTaskFragmentKind(fragment: string, args: readonly unknown[]) {
    if (!fragment || fragment.includes(';')) return '';
    if (fragment.includes('engineering_subject') && !(process.env.NODE_ENV === 'production' && engineeringVerificationContext())) return '';
    if ((fragment.match(/\?/g) ?? []).length !== args.length) return '';
    return 'operations_rd_staff_task_read_row_frag';
}
export function nativeTaskReadRepository(database:SqlDatabase,projectReadWhere='TRUE',workReadArgs:(string|number|null)[]=[]):StaffTaskReadPorts<SqlStatement>['repository']{return{async readGetTaskRow(id: string, companyId: string, userId: string, userId2: string, userId3: string, userId4: string, userId5: string, userId6: string, userId7: string, userId8: string) {
            const kind = staffTaskFragmentKind(projectReadWhere, workReadArgs);
            if (kind) {
                const planned = await nativeOperationsFragmentReadSql(kind, [id, companyId, userId, userId2, userId3, userId4, userId5, userId6, userId7, userId8, ...workReadArgs], projectReadWhere);
                return (await executeNativeAll<TaskRow>(database, planned)).results[0] ?? null;
            }
            const planned = await nativeOperationsFragmentReadSql('', [id, companyId, userId, userId2, userId3, userId4, userId5, userId6, userId7, userId8, ...workReadArgs], projectReadWhere);
            return (await executeNativeAll<TaskRow>(database, planned)).results[0] ?? null;
        },guard3(key: string, step: string, id: string, version: number, companyId: string, value: string[]) {
            return nativeOperationsGuard(database,key,step,'operations_rd_guard_task_source_read',[id,version,companyId,...value]);
        }};}
function application(database:SqlDatabase,projectReadWhere='TRUE',workReadArgs:(string|number|null)[]=[]){return createStaffTaskRead({repository:nativeTaskReadRepository(database,projectReadWhere,workReadArgs),readablePost:(...args)=>fromNative(()=>readablePost(database,...args)),approvalView:(...args)=>fromNative(()=>approvalView(database,...args)),taskRoute:(...args)=>fromNative(()=>taskRoute(database,...args))});}
async function fromNative<Result>(run: () => Promise<Result> | Result): Promise<Result> {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof NativeApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function invoke<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new NativeApiError(error.status, error.code, error.message);
        throw error;
    }
}
function invokeSync<Result>(run: () => Result) {
    try {
        return run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new NativeApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function getTask(db: SqlDatabase, actor: StaffActor, id: string) { await projectTaskPurchaseAccess(db,actor,id);await workTaskPurchaseAccess(db,actor,id);const project=await projectTaskReadScope(db,actor),work=await workTaskReadScope(db,actor);return invoke(() => application(db,`(${project.where}) AND (${work.where})`,work.args).getTask(actor, id)); }
export function taskSourceReadGuard(db: SqlDatabase, actor: StaffActor, id: string, version: number, key: string, step: string) { return invokeSync(() => application(db).taskSourceReadGuard(actor, id, version, key, step)); }

export function canAttachTask(actor: StaffActor, task: TaskRow) { return invokeSync(() => pureCanAttachTask(actor, task)); }
export async function taskWorkState(db: SqlDatabase, actor: StaffActor, task: TaskRow): Promise<TaskWorkState> { return workTaskWorkState(db,actor,task.id,await projectTaskWorkState(db,actor,task.id,await invoke(() => application(db).taskWorkState(actor, task)))); }
