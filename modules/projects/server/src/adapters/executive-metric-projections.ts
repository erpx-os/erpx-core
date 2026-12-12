import {projectMetricSource} from "@erpx/projects-server/adapters/metric-purchases";
import { nativeMetricSources } from '@erpx/platform-runtime-server/public/executive/native-reads';
import "server-only";
import { type Breakdown, type Filters, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { projectDependencyBlockerCohort, projectMilestoneOverdueCohort } from '@erpx/platform-runtime-server/public/executive/project-milestone-access';
import { specs } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSnapshot, RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {nativeProjectReadPlan} from './native-projects-read';
/** Census dispatch for the native grouped reads (see the Rust registry
 * blocks): breakdown collapses exactly as the branches below, the enforced
 * arm is the purchase-source args arm (exec-evidence precedent), the fixed
 * production `FALSE` scheduled render selects the `_PROD` enforced kinds,
 * and any other (engineering) scheduled render selects the `_ENG` template
 * with the exact predicate string returned for the trailing wire value;
 * the native planner strictly validates it and rejects drift. */
function execMetricKind(id: MetricId, breakdown: Breakdown, enforced: boolean) {
    const scheduled = enforced ? scheduledFeaturePredicate('project_metric_owned.company_id', 'projects') : null;
    const sel = (open: string, enf: string, prod: string, eng: string) => enforced
        ? (scheduled === 'FALSE' ? { kind: prod, scheduled: null } : scheduled === 'TRUE' ? { kind: enf, scheduled: null } : { kind: eng, scheduled })
        : { kind: open, scheduled: null };
    if (id === 'projects') return sel('projects_rd_exec_metric_projects_open', 'projects_rd_exec_metric_projects_enforced', 'projects_rd_exec_metric_projects_enforced_prod', 'projects_rd_exec_metric_projects_enforced_eng');
    if (id === 'overdue-project-milestones') {
        const shape = breakdown === 'project' ? 'PROJECT' : breakdown === 'owner' ? 'OWNER' : breakdown === 'age-band' ? 'AGE_BAND' : breakdown === 'default' ? 'DEFAULT' : 'OTHER';
        const kinds = {
            PROJECT: ['projects_rd_exec_metric_overdue_milestones_open_project', 'projects_rd_exec_metric_overdue_milestones_enforced_project', 'projects_rd_exec_metric_overdue_milestones_enforced_project_prod', 'projects_rd_exec_metric_overdue_milestones_enforced_project_eng'],
            OWNER: ['projects_rd_exec_metric_overdue_milestones_open_owner', 'projects_rd_exec_metric_overdue_milestones_enforced_owner', 'projects_rd_exec_metric_overdue_milestones_enforced_owner_prod', 'projects_rd_exec_metric_overdue_milestones_enforced_owner_eng'],
            AGE_BAND: ['projects_rd_exec_metric_overdue_milestones_open_age_band', 'projects_rd_exec_metric_overdue_milestones_enforced_age_band', 'projects_rd_exec_metric_overdue_milestones_enforced_age_band_prod', 'projects_rd_exec_metric_overdue_milestones_enforced_age_band_eng'],
            DEFAULT: ['projects_rd_exec_metric_overdue_milestones_open_default', 'projects_rd_exec_metric_overdue_milestones_enforced_default', 'projects_rd_exec_metric_overdue_milestones_enforced_default_prod', 'projects_rd_exec_metric_overdue_milestones_enforced_default_eng'],
            OTHER: ['projects_rd_exec_metric_overdue_milestones_open_other', 'projects_rd_exec_metric_overdue_milestones_enforced_other', 'projects_rd_exec_metric_overdue_milestones_enforced_other_prod', 'projects_rd_exec_metric_overdue_milestones_enforced_other_eng'],
        } as const;
        const [open, enf, prod, eng] = kinds[shape];
        return sel(open, enf, prod, eng);
    }
    if (id === 'project-dependency-blockers') return breakdown === 'project'
        ? sel('projects_rd_exec_metric_dependency_blockers_open_project', 'projects_rd_exec_metric_dependency_blockers_enforced_project', 'projects_rd_exec_metric_dependency_blockers_enforced_project_prod', 'projects_rd_exec_metric_dependency_blockers_enforced_project_eng')
        : sel('projects_rd_exec_metric_dependency_blockers_open_default', 'projects_rd_exec_metric_dependency_blockers_enforced_default', 'projects_rd_exec_metric_dependency_blockers_enforced_default_prod', 'projects_rd_exec_metric_dependency_blockers_enforced_default_eng');
    if (id === 'project-actual-hours') return breakdown === 'month'
        ? sel('projects_rd_exec_metric_actual_hours_open_month', 'projects_rd_exec_metric_actual_hours_enforced_month', 'projects_rd_exec_metric_actual_hours_enforced_month_prod', 'projects_rd_exec_metric_actual_hours_enforced_month_eng')
        : breakdown === 'project'
            ? sel('projects_rd_exec_metric_actual_hours_open_project', 'projects_rd_exec_metric_actual_hours_enforced_project', 'projects_rd_exec_metric_actual_hours_enforced_project_prod', 'projects_rd_exec_metric_actual_hours_enforced_project_eng')
            : sel('projects_rd_exec_metric_actual_hours_open_default', 'projects_rd_exec_metric_actual_hours_enforced_default', 'projects_rd_exec_metric_actual_hours_enforced_default_prod', 'projects_rd_exec_metric_actual_hours_enforced_default_eng');
    if (id === 'project-posted-cost') return breakdown === 'month'
        ? sel('projects_rd_exec_metric_posted_cost_open_month', 'projects_rd_exec_metric_posted_cost_enforced_month', 'projects_rd_exec_metric_posted_cost_enforced_month_prod', 'projects_rd_exec_metric_posted_cost_enforced_month_eng')
        : breakdown === 'project'
            ? sel('projects_rd_exec_metric_posted_cost_open_project', 'projects_rd_exec_metric_posted_cost_enforced_project', 'projects_rd_exec_metric_posted_cost_enforced_project_prod', 'projects_rd_exec_metric_posted_cost_enforced_project_eng')
            : sel('projects_rd_exec_metric_posted_cost_open_default', 'projects_rd_exec_metric_posted_cost_enforced_default', 'projects_rd_exec_metric_posted_cost_enforced_default_prod', 'projects_rd_exec_metric_posted_cost_enforced_default_eng');
    return null;
}
export async function readExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    const spec = specs[id];
    const projectSource=await projectMetricSource(sourceDb,a,id);
    let values: unknown[] = [], referenceAtOverride: number | null = null;
    if (id === "projects") {
        values = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, a.userId, a.userId, Date.parse(f.from), Date.parse(f.to) + 86400000];
    }
    if (id === "overdue-project-milestones") {
        referenceAtOverride = Date.now();
        values = projectMilestoneOverdueCohort(a, f, referenceAtOverride).values;
    }
    if (id === "project-dependency-blockers") {
        values = projectDependencyBlockerCohort(a, f).values;
    }
    if (id === "project-actual-hours") {
        values = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, a.userId, a.userId, f.from, f.to];
    }
    if (id === "project-posted-cost") {
        values = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, a.userId, a.userId, f.currency, f.from, f.to];
    }
    values=[...projectSource.args,...values];
    const dispatch=execMetricKind(id,breakdown,projectSource.args.length>0);
    const ageBand=dispatch!==null&&id==='overdue-project-milestones'&&breakdown==='age-band';
    // Age-band binds interleave the one captured now around the prefixed
    // values (label slots, then group slots). The source() derived query
    // cuts the GROUP BY arm, so its trailing two group-now slots are
    // dropped there; the label slots and every middle bind stay aligned
    // (census-verified byte-equal derived bodies, open and enforced).
    const planValues=ageBand?[referenceAtOverride,referenceAtOverride,...values,referenceAtOverride,referenceAtOverride]:values;
    const planned=dispatch?await nativeProjectReadPlan(dispatch.kind,dispatch.scheduled?[...planValues,dispatch.scheduled]:planValues):null;
    if(!planned)throw new ApiError(503,'PROJECTS_NATIVE_READ_UNAVAILABLE','The native Projects read service is unavailable.');
    const raw=(await executeNativeAll<RawMetricRow>(sourceDb,planned)).results;
    return { raw, referenceAtOverride, source: async (group, reported) => {await projectMetricSource(sourceDb,a,id);return nativeMetricSources(a, { metric: id, owner: "projects", kind: dispatch?.kind ?? '', values: ageBand?[...planned.values.slice(0,-2)]:[...planned.values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported });}, watermarks: async () => [] };
}
