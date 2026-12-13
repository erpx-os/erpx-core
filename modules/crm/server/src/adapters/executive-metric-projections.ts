import {crmMetricSource,crmOverdueFollowupMetricSource} from "@erpx/crm-server/adapters/metric-purchases";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import {nativeCrmReadPlan} from './native-crm-read';
/** Executive metric reads are native owner plans (16 census statements in
 * `native_read_analytics_sql.rs`: per metric, the legacy and enforced
 * purchased-source tiers crossed with the collapsed breakdown labels).
 * Dispatch is exact: the pipeline tier is the purchased source's bind
 * count (0 = legacy, non-zero = enforced scoped source), the overdue tier
 * is `crmOverdueFollowupMetricSource`'s enforced flag, and the label follows the
 * retired ternary collapses (pipeline: branch/month, else stage;
 * overdue: status/branch/department/month, else the default label).
 * The planned SQL text and values are handed to `nativeMetricSources`
 * unchanged for the source drilldown, as the retired builder composed them. */
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id], scopeArgs = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];
    const overdue=id==="overdue-followups"?await crmOverdueFollowupMetricSource(sourceDb,a):null;
    const purchased=overdue??await crmMetricSource(sourceDb,a,id);
    let kind = '', values: unknown[] = [];
    const referenceAtOverride: number | null = null;
    if (id === "opportunity-pipeline") {
        kind = purchased.args.length === 0
            ? breakdown === "branch" ? 'crm_rd_analytics_metric_opportunity_pipeline_branch'
                : breakdown === "month" ? 'crm_rd_analytics_metric_opportunity_pipeline_month' : 'crm_rd_analytics_metric_opportunity_pipeline'
            : breakdown === "branch" ? 'crm_rd_analytics_metric_opportunity_pipeline_enforced_branch'
                : breakdown === "month" ? 'crm_rd_analytics_metric_opportunity_pipeline_enforced_month' : 'crm_rd_analytics_metric_opportunity_pipeline_enforced';
        values = [...purchased.args,...scopeArgs, f.currency, f.from, f.to];
    }
    if (id === "overdue-followups") {
        kind = !overdue?.enforced
            ? breakdown === "status" ? 'crm_rd_analytics_metric_overdue_followups_status'
                : breakdown === "branch" ? 'crm_rd_analytics_metric_overdue_followups_branch'
                    : breakdown === "department" ? 'crm_rd_analytics_metric_overdue_followups_department'
                        : breakdown === "month" ? 'crm_rd_analytics_metric_overdue_followups_month' : 'crm_rd_analytics_metric_overdue_followups'
            : breakdown === "status" ? 'crm_rd_analytics_metric_overdue_followups_enforced_status'
                : breakdown === "branch" ? 'crm_rd_analytics_metric_overdue_followups_enforced_branch'
                    : breakdown === "department" ? 'crm_rd_analytics_metric_overdue_followups_enforced_department'
                        : breakdown === "month" ? 'crm_rd_analytics_metric_overdue_followups_enforced_month' : 'crm_rd_analytics_metric_overdue_followups_enforced';
        values = [...(overdue?.args??[]),...scopeArgs, f.from, f.to];
    }
    const planned = await nativeCrmReadPlan(kind, values);
    const raw = (await executeNativeAll<RawMetricRow>(sourceDb, planned)).results;
    return { raw, referenceAtOverride, source: async (group, reported) => {await (overdue?crmOverdueFollowupMetricSource(sourceDb,a):crmMetricSource(sourceDb,a,id));return nativeMetricSources(a, { metric: id, owner: "crm", kind: kind, values: [...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
