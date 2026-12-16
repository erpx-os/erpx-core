import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { nativePeoplePayrollReadPlan } from './native-people-payroll-read';
/** Executive metric reads are native owner plans (12 census statements in
 * `native_read_sql.rs`: per metric, the collapsed breakdown labels —
 * headcount default/branch/department/level, approved-leave-duration
 * default/branch/department, authorized-overtime-duration
 * default/branch/department, payroll-summary default/month). Dispatch is
 * exact: a kind is selected only from the retired breakdown ternaries, so
 * every rendered label matches a registered statement byte-for-byte, and a
 * metric id with no retired statement fails closed in the native plan
 * instead of preparing empty SQL. The planned SQL text and values are
 * handed to `nativeMetricSources` unchanged for the source drilldown, as the
 * retired builder composed them. */
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    if (id === "headcount") {
        kind = breakdown === "branch" ? 'people_payroll_rd_exec_metric_headcount_branch' : breakdown === "department" ? 'people_payroll_rd_exec_metric_headcount_department' : breakdown === "level" ? 'people_payroll_rd_exec_metric_headcount_level' : 'people_payroll_rd_exec_metric_headcount_default';
        values = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];
    }
    if (id === "approved-leave-duration") {
        kind = breakdown === "branch" ? 'people_payroll_rd_exec_metric_approved_leave_duration_branch' : breakdown === "department" ? 'people_payroll_rd_exec_metric_approved_leave_duration_department' : 'people_payroll_rd_exec_metric_approved_leave_duration_default';
        values = [a.companyId, f.from, f.to, a.branchId, a.branchId, a.departmentId, a.departmentId, a.userId, a.userId, a.userId, a.assignmentId, a.userId, a.assignmentId];
    }
    if (id === "authorized-overtime-duration") {
        kind = breakdown === "branch" ? 'people_payroll_rd_exec_metric_authorized_overtime_duration_branch' : breakdown === "department" ? 'people_payroll_rd_exec_metric_authorized_overtime_duration_department' : 'people_payroll_rd_exec_metric_authorized_overtime_duration_default';
        values = [a.companyId, f.from, f.to, a.branchId, a.branchId, a.departmentId, a.departmentId, a.userId, a.userId, a.assignmentId];
    }
    if (id === "payroll-summary") {
        kind = breakdown === "month" ? 'people_payroll_rd_exec_metric_payroll_summary_month' : 'people_payroll_rd_exec_metric_payroll_summary_default';
        values = [a.companyId, f.currency, f.from, f.to];
    }
    const planned = await nativePeoplePayrollReadPlan(kind, values);
    if (!planned) throw new ApiError(503, 'PEOPLE_PAYROLL_NATIVE_READ_UNAVAILABLE', 'The native People Payroll read service is unavailable.');
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: (group, reported) => nativeMetricSources(a, { metric: id, owner: "people_payroll", kind: kind, values: planned.values, selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }), watermarks: async () => [] };
}
