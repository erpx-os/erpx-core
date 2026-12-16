import "server-only";
import { type Filters } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import { PayrollSummaryEvidenceRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
function payrollSummaryRows(db: SqlDatabase, actor: WorkContext, filters: Filters, query = "", cursor?: {
    periodEnd: string;
    id: string;
}, recordId?: string, limit = 25) {
    const q = query || null;
    return nativePeoplePayrollReadAll<PayrollSummaryEvidenceRow>('people_payroll_rd_exec_payroll_summary',[
        actor.companyId, filters.currency, filters.from, filters.to,
        q, q,
        cursor ? 'cursor' : null, cursor?.periodEnd ?? null, cursor?.id ?? null,
        recordId ? recordId : null, recordId ?? null,
        recordId ? 1 : limit,
    ],db);
}
function approvedLeaveEvidenceRows(db: SqlDatabase, actor: WorkContext, filters: Filters, query = "", cursor?: {
    date: string;
    id: string;
}, recordId?: string, limit = 25) {
    const q = query || null;
    return nativePeoplePayrollReadAll<{
        id: string;
        number?: string;
        start_date?: string;
        end_date?: string;
        units?: string;
        days?: number;
        work_date?: string;
        minutes?: string;
        request_version?: number;
        state: string;
        version: number;
    }>('people_payroll_rd_exec_approved_leave',[
        actor.companyId, filters.from, filters.to, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId,
        actor.userId, actor.userId, actor.userId, actor.assignmentId, actor.userId, actor.assignmentId,
        q, q,
        cursor ? 'cursor' : null, cursor?.date ?? null, cursor?.id ?? null,
        recordId ? recordId : null, recordId ?? null,
        recordId ? 1 : limit,
    ],db);
}
function authorizedOvertimeEvidenceRows(db: SqlDatabase, actor: WorkContext, filters: Filters, query = "", cursor?: {
    date: string;
    id: string;
}, recordId?: string, limit = 25) {
    const q = query || null;
    return nativePeoplePayrollReadAll<{
        id: string;
        number?: string;
        start_date?: string;
        end_date?: string;
        units?: string;
        days?: number;
        work_date?: string;
        minutes?: string;
        request_version?: number;
        state: string;
        version: number;
    }>('people_payroll_rd_exec_authorized_overtime',[
        actor.companyId, filters.from, filters.to, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId,
        actor.userId, actor.userId, actor.assignmentId,
        q, q,
        cursor ? 'cursor' : null, cursor?.date ?? null, cursor?.id ?? null,
        recordId ? recordId : null, recordId ?? null,
        recordId ? 1 : limit,
    ],db);
}
export function executiveMainEvidenceSources(db: SqlDatabase) {
    return { async factsSearchPayrollSummaryEvidence(actor: WorkContext, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "payroll-summary";
            cursor?: string | undefined;
        }, cursor: {
            periodEnd: string;
            id: string;
        } | null): Promise<{
            rows: PayrollSummaryEvidenceRow[];
        }> { const rows = (await payrollSummaryRows(db, actor, input.filters, input.query, cursor ?? undefined, undefined, input.limit + 1)).results; return { rows }; }, async factsReadPayrollSummaryEvidence(actor: WorkContext, filters: {
            from: string;
            to: string;
            currency: string;
        }, recordId: string): Promise<{
            row: PayrollSummaryEvidenceRow | null;
        }> { const row = (await payrollSummaryRows(db, actor, filters, "", undefined, recordId, 1)).results[0] ?? null; return { row }; }, async factsSearchPeopleLeaveOvertimeEvidence(leave: boolean, actor: WorkContext, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "approved-leave-duration" | "authorized-overtime-duration";
            cursor?: string | undefined;
        }, cursor: {
            date: string;
            id: string;
        } | null): Promise<{
            rows: {
                id: string;
                number?: string;
                start_date?: string;
                end_date?: string;
                units?: string;
                days?: number;
                work_date?: string;
                minutes?: string;
                request_version?: number;
                state: string;
                version: number;
            }[];
        }> {
            const rows = (await (leave
                ? approvedLeaveEvidenceRows(db, actor, input.filters, input.query, cursor ?? undefined, undefined, input.limit + 1)
                : authorizedOvertimeEvidenceRows(db, actor, input.filters, input.query, cursor ?? undefined, undefined, input.limit + 1))
                ).results;

            return { rows };
        }, async leaveEvidenceRow(actor: WorkContext, filters: Filters, recordId: string): Promise<{
            id: string;
            number: string;
            start_date: string;
            end_date: string;
            units: string;
            days: number;
            state: string;
            version: number;
        } | null> {
            return (await approvedLeaveEvidenceRows(db, actor, filters, "", undefined, recordId, 1)).results[0] as {
                id: string;
                number: string;
                start_date: string;
                end_date: string;
                units: string;
                days: number;
                state: string;
                version: number;
            } | null;
        }, async leaveEvidenceVisibility(actor: WorkContext, recordId: string): Promise<Record<string, unknown> | null> {
            return nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_exec_leave_visibility',[recordId, actor.companyId, actor.userId, actor.userId, actor.userId, actor.assignmentId, actor.userId, actor.assignmentId],db).then(result=>(result.results[0] as Record<string,unknown>|undefined)??null);
        } };
}
