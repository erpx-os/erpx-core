import {workTaskProjectionReadScope} from "@erpx/operations-server/adapters/record-purchases";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { operationsTaskCohort, operationsTaskVisibility } from "@erpx/platform-runtime-server/public/executive/operations-access";
import { OperationsEvidenceRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
import { nativeOperationsReadAll, nativeOperationsReadFirst, nativeOperationsFragmentReadAll, nativeOperationsFragmentReadFirst } from './native-operations-read';
import {engineeringVerificationContext} from '@erpx/platform-administration-server/public/engineering-verification';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
const SEARCH_KINDS = new Map<string, string>([
    ['DEPT_OPEN_Q0C0', 'operations_rd_exec_main_evidence_search_dept_open_q0c0'],
    ['DEPT_OPEN_Q0C1', 'operations_rd_exec_main_evidence_search_dept_open_q0c1'],
    ['DEPT_OPEN_Q1C0', 'operations_rd_exec_main_evidence_search_dept_open_q1c0'],
    ['DEPT_OPEN_Q1C1', 'operations_rd_exec_main_evidence_search_dept_open_q1c1'],
    ['DEPT_RTIME_Q0C0', 'operations_rd_exec_main_evidence_search_dept_rtime_q0c0'],
    ['DEPT_RTIME_Q0C1', 'operations_rd_exec_main_evidence_search_dept_rtime_q0c1'],
    ['DEPT_RTIME_Q1C0', 'operations_rd_exec_main_evidence_search_dept_rtime_q1c0'],
    ['DEPT_RTIME_Q1C1', 'operations_rd_exec_main_evidence_search_dept_rtime_q1c1'],
    ['DEPT_ESC_Q0C0', 'operations_rd_exec_main_evidence_search_dept_esc_q0c0'],
    ['DEPT_ESC_Q0C1', 'operations_rd_exec_main_evidence_search_dept_esc_q0c1'],
    ['DEPT_ESC_Q1C0', 'operations_rd_exec_main_evidence_search_dept_esc_q1c0'],
    ['DEPT_ESC_Q1C1', 'operations_rd_exec_main_evidence_search_dept_esc_q1c1'],
    ['BRANCH_OPEN_Q0C0', 'operations_rd_exec_main_evidence_search_branch_open_q0c0'],
    ['BRANCH_OPEN_Q0C1', 'operations_rd_exec_main_evidence_search_branch_open_q0c1'],
    ['BRANCH_OPEN_Q1C0', 'operations_rd_exec_main_evidence_search_branch_open_q1c0'],
    ['BRANCH_OPEN_Q1C1', 'operations_rd_exec_main_evidence_search_branch_open_q1c1'],
    ['BRANCH_RTIME_Q0C0', 'operations_rd_exec_main_evidence_search_branch_rtime_q0c0'],
    ['BRANCH_RTIME_Q0C1', 'operations_rd_exec_main_evidence_search_branch_rtime_q0c1'],
    ['BRANCH_RTIME_Q1C0', 'operations_rd_exec_main_evidence_search_branch_rtime_q1c0'],
    ['BRANCH_RTIME_Q1C1', 'operations_rd_exec_main_evidence_search_branch_rtime_q1c1'],
    ['BRANCH_ESC_Q0C0', 'operations_rd_exec_main_evidence_search_branch_esc_q0c0'],
    ['BRANCH_ESC_Q0C1', 'operations_rd_exec_main_evidence_search_branch_esc_q0c1'],
    ['BRANCH_ESC_Q1C0', 'operations_rd_exec_main_evidence_search_branch_esc_q1c0'],
    ['BRANCH_ESC_Q1C1', 'operations_rd_exec_main_evidence_search_branch_esc_q1c1'],
]);
const READ_KINDS = new Map<string, string>([
    ['DEPT_OPEN', 'operations_rd_exec_main_evidence_read_dept_open'],
    ['DEPT_RTIME', 'operations_rd_exec_main_evidence_read_dept_rtime'],
    ['DEPT_ESC', 'operations_rd_exec_main_evidence_read_dept_esc'],
    ['BRANCH_OPEN', 'operations_rd_exec_main_evidence_read_branch_open'],
    ['BRANCH_RTIME', 'operations_rd_exec_main_evidence_read_branch_rtime'],
    ['BRANCH_ESC', 'operations_rd_exec_main_evidence_read_branch_esc'],
]);
const SEARCH_FRAG_KINDS = new Map<string, string>([
    ['DEPT_OPEN_Q0C0', 'operations_rd_exec_main_evidence_search_dept_open_q0c0_frag'],
    ['DEPT_OPEN_Q0C1', 'operations_rd_exec_main_evidence_search_dept_open_q0c1_frag'],
    ['DEPT_OPEN_Q1C0', 'operations_rd_exec_main_evidence_search_dept_open_q1c0_frag'],
    ['DEPT_OPEN_Q1C1', 'operations_rd_exec_main_evidence_search_dept_open_q1c1_frag'],
    ['DEPT_RTIME_Q0C0', 'operations_rd_exec_main_evidence_search_dept_rtime_q0c0_frag'],
    ['DEPT_RTIME_Q0C1', 'operations_rd_exec_main_evidence_search_dept_rtime_q0c1_frag'],
    ['DEPT_RTIME_Q1C0', 'operations_rd_exec_main_evidence_search_dept_rtime_q1c0_frag'],
    ['DEPT_RTIME_Q1C1', 'operations_rd_exec_main_evidence_search_dept_rtime_q1c1_frag'],
    ['DEPT_ESC_Q0C0', 'operations_rd_exec_main_evidence_search_dept_esc_q0c0_frag'],
    ['DEPT_ESC_Q0C1', 'operations_rd_exec_main_evidence_search_dept_esc_q0c1_frag'],
    ['DEPT_ESC_Q1C0', 'operations_rd_exec_main_evidence_search_dept_esc_q1c0_frag'],
    ['DEPT_ESC_Q1C1', 'operations_rd_exec_main_evidence_search_dept_esc_q1c1_frag'],
    ['BRANCH_OPEN_Q0C0', 'operations_rd_exec_main_evidence_search_branch_open_q0c0_frag'],
    ['BRANCH_OPEN_Q0C1', 'operations_rd_exec_main_evidence_search_branch_open_q0c1_frag'],
    ['BRANCH_OPEN_Q1C0', 'operations_rd_exec_main_evidence_search_branch_open_q1c0_frag'],
    ['BRANCH_OPEN_Q1C1', 'operations_rd_exec_main_evidence_search_branch_open_q1c1_frag'],
    ['BRANCH_RTIME_Q0C0', 'operations_rd_exec_main_evidence_search_branch_rtime_q0c0_frag'],
    ['BRANCH_RTIME_Q0C1', 'operations_rd_exec_main_evidence_search_branch_rtime_q0c1_frag'],
    ['BRANCH_RTIME_Q1C0', 'operations_rd_exec_main_evidence_search_branch_rtime_q1c0_frag'],
    ['BRANCH_RTIME_Q1C1', 'operations_rd_exec_main_evidence_search_branch_rtime_q1c1_frag'],
    ['BRANCH_ESC_Q0C0', 'operations_rd_exec_main_evidence_search_branch_esc_q0c0_frag'],
    ['BRANCH_ESC_Q0C1', 'operations_rd_exec_main_evidence_search_branch_esc_q0c1_frag'],
    ['BRANCH_ESC_Q1C0', 'operations_rd_exec_main_evidence_search_branch_esc_q1c0_frag'],
    ['BRANCH_ESC_Q1C1', 'operations_rd_exec_main_evidence_search_branch_esc_q1c1_frag'],
]);
const READ_FRAG_KINDS = new Map<string, string>([
    ['DEPT_OPEN', 'operations_rd_exec_main_evidence_read_dept_open_frag'],
    ['DEPT_RTIME', 'operations_rd_exec_main_evidence_read_dept_rtime_frag'],
    ['DEPT_ESC', 'operations_rd_exec_main_evidence_read_dept_esc_frag'],
    ['BRANCH_OPEN', 'operations_rd_exec_main_evidence_read_branch_open_frag'],
    ['BRANCH_RTIME', 'operations_rd_exec_main_evidence_read_branch_rtime_frag'],
    ['BRANCH_ESC', 'operations_rd_exec_main_evidence_read_branch_esc_frag'],
]);
const SEARCH_FRAG_NA_KINDS = new Map<string, string>([
    ['DEPT_OPEN_Q0C0', 'operations_rd_exec_main_evidence_search_dept_open_q0c0_frag_na'],
    ['DEPT_OPEN_Q0C1', 'operations_rd_exec_main_evidence_search_dept_open_q0c1_frag_na'],
    ['DEPT_OPEN_Q1C0', 'operations_rd_exec_main_evidence_search_dept_open_q1c0_frag_na'],
    ['DEPT_OPEN_Q1C1', 'operations_rd_exec_main_evidence_search_dept_open_q1c1_frag_na'],
    ['DEPT_RTIME_Q0C0', 'operations_rd_exec_main_evidence_search_dept_rtime_q0c0_frag_na'],
    ['DEPT_RTIME_Q0C1', 'operations_rd_exec_main_evidence_search_dept_rtime_q0c1_frag_na'],
    ['DEPT_RTIME_Q1C0', 'operations_rd_exec_main_evidence_search_dept_rtime_q1c0_frag_na'],
    ['DEPT_RTIME_Q1C1', 'operations_rd_exec_main_evidence_search_dept_rtime_q1c1_frag_na'],
    ['DEPT_ESC_Q0C0', 'operations_rd_exec_main_evidence_search_dept_esc_q0c0_frag_na'],
    ['DEPT_ESC_Q0C1', 'operations_rd_exec_main_evidence_search_dept_esc_q0c1_frag_na'],
    ['DEPT_ESC_Q1C0', 'operations_rd_exec_main_evidence_search_dept_esc_q1c0_frag_na'],
    ['DEPT_ESC_Q1C1', 'operations_rd_exec_main_evidence_search_dept_esc_q1c1_frag_na'],
    ['BRANCH_OPEN_Q0C0', 'operations_rd_exec_main_evidence_search_branch_open_q0c0_frag_na'],
    ['BRANCH_OPEN_Q0C1', 'operations_rd_exec_main_evidence_search_branch_open_q0c1_frag_na'],
    ['BRANCH_OPEN_Q1C0', 'operations_rd_exec_main_evidence_search_branch_open_q1c0_frag_na'],
    ['BRANCH_OPEN_Q1C1', 'operations_rd_exec_main_evidence_search_branch_open_q1c1_frag_na'],
    ['BRANCH_RTIME_Q0C0', 'operations_rd_exec_main_evidence_search_branch_rtime_q0c0_frag_na'],
    ['BRANCH_RTIME_Q0C1', 'operations_rd_exec_main_evidence_search_branch_rtime_q0c1_frag_na'],
    ['BRANCH_RTIME_Q1C0', 'operations_rd_exec_main_evidence_search_branch_rtime_q1c0_frag_na'],
    ['BRANCH_RTIME_Q1C1', 'operations_rd_exec_main_evidence_search_branch_rtime_q1c1_frag_na'],
    ['BRANCH_ESC_Q0C0', 'operations_rd_exec_main_evidence_search_branch_esc_q0c0_frag_na'],
    ['BRANCH_ESC_Q0C1', 'operations_rd_exec_main_evidence_search_branch_esc_q0c1_frag_na'],
    ['BRANCH_ESC_Q1C0', 'operations_rd_exec_main_evidence_search_branch_esc_q1c0_frag_na'],
    ['BRANCH_ESC_Q1C1', 'operations_rd_exec_main_evidence_search_branch_esc_q1c1_frag_na'],
]);
const READ_FRAG_NA_KINDS = new Map<string, string>([
    ['DEPT_OPEN', 'operations_rd_exec_main_evidence_read_dept_open_frag_na'],
    ['DEPT_RTIME', 'operations_rd_exec_main_evidence_read_dept_rtime_frag_na'],
    ['DEPT_ESC', 'operations_rd_exec_main_evidence_read_dept_esc_frag_na'],
    ['BRANCH_OPEN', 'operations_rd_exec_main_evidence_read_branch_open_frag_na'],
    ['BRANCH_RTIME', 'operations_rd_exec_main_evidence_read_branch_rtime_frag_na'],
    ['BRANCH_ESC', 'operations_rd_exec_main_evidence_read_branch_esc_frag_na'],
]);
/** Exact native dispatch for the open-purchase census shapes (search 24,
 *  read 6). A kind is selected only when the purchase scope rendered above
 *  is the literal TRUE open scope (Work+Projects both disabled, no binds),
 *  the actor carries an assignment (the social-post fence bind is present),
 *  and no fragment carries a scheduled-feature rollout/engineering form.
 *  The open SQL was probed byte-identical under NODE_ENV=production (no
 *  scheduledFeaturePredicate exists in the visibility/cohort/evidence
 *  chain); forms carrying company_feature_rollouts/engineering_subject
 *  text in that scope fail closed locally (503, no retained prepare).
 *  Assignment-absent shapes likewise cannot use the flat dispatch and
 *  route through the assignment-absent fragment templates below.
 *  Binds/order and the visibility/cohort/purchase calls above are
 *  unchanged.
 *  Non-TRUE purchase shapes (shadow/enforced classes) go through the
 *  fragment channel instead: the *_frag templates (24 search + 6 read)
 *  are byte-derived from the flat kinds above by replacing the purchase
 *  TRUE sentinel with the fragment marker, and the already-rendered
 *  purchase.where is spliced at the marker by the Rust planner. Census
 *  (26 purchase reps: 18 web classes + 8 handover-unit, every template;
 *  assembled sha256 == rendered site sha256, 780 assign-present checks)
 *  proves assembly byte-identical for every non-TRUE class because the
 *  fragment passes verbatim. Binds stay in caller order around the
 *  marker (alert/visibility/cohort before, query/cursor/limit or task
 *  id after, fragment binds at the marker). Assignment-absent shapes
 *  (visibility fence differs by one bind) use the *_frag_na templates
 *  (24 search + 6 read; same census, 780 NA assembly checks) selected
 *  by the same assignment truthiness that renders the fence; their
 *  TRUE-purchase shapes (fragment `TRUE`, zero binds) likewise assemble
 *  through the same NA templates when the flat dispatch's assignment
 *  gate declines (census-verified assembly, 30 combos).
 *  Scheduled-form text in visibility/cohort (the fixed templates carry
 *  none), an engineering_subject purchase fragment outside production
 *  with an eng context, and unsafe fragments (empty/;/
 *  placeholder-mismatch) fail closed locally with the bridge-identical
 *  503 — no empty-kind planner fetch (these classes are unreachable for
 *  helper-rendered fragments: the purchase producer renders a
 *  non-empty, semicolon-free fragment with placeholders in lockstep,
 *  and the engineering marker appears only under that same context); a
 *  rollout purchase fragment otherwise passes verbatim at the marker. */
function openEvidenceKind(kinds: Map<string, string>, actor: WorkContext, metric: string, suffix: string, scopeSql: string) {
    if (!actor.assignmentId || scopeSql.includes('company_feature_rollouts') || scopeSql.includes('engineering_subject')) return '';
    const vis = actor.departmentId ? 'DEPT' : 'BRANCH';
    const short = metric === 'open-operations-exceptions' ? 'OPEN' : metric === 'exception-resolution-time' ? 'RTIME' : 'ESC';
    return kinds.get(`${vis}_${short}${suffix}`) ?? '';
}
function evidenceFragmentKind(kinds: Map<string, string>, naKinds: Map<string, string>, actor: WorkContext, metric: string, suffix: string, scopeSql: string, purchase: { where: string; args: unknown[] }) {
    if (!purchase.where || purchase.where.includes(';')) return '';
    // scopeSql is visibility+cohort only: scheduled-form text there has no
    // bytes in the fixed templates, so it fails closed. The purchase
    // fragment itself passes verbatim at the marker (rollout admitted;
    // engineering only under production with an eng context).
    if (scopeSql.includes('company_feature_rollouts') || scopeSql.includes('engineering_subject')) return '';
    if (purchase.where.includes('engineering_subject') && !(process.env.NODE_ENV === 'production' && engineeringVerificationContext())) return '';
    if ((purchase.where.match(/\?/g) ?? []).length !== purchase.args.length) return '';
    const vis = actor.departmentId ? 'DEPT' : 'BRANCH';
    const short = metric === 'open-operations-exceptions' ? 'OPEN' : metric === 'exception-resolution-time' ? 'RTIME' : 'ESC';
    return (actor.assignmentId ? kinds : naKinds).get(`${vis}_${short}${suffix}`) ?? '';
}
function evidenceFragmentUnavailable(): never {
    throw new ApiError(503, 'OPERATIONS_NATIVE_READ_UNAVAILABLE', 'The native Operations read service is unavailable.');
}
export function executiveMainEvidenceSources(db: SqlDatabase) {
    return { async factsSearchOperationsEvidence(actor: WorkContext, referenceAt: number, metric: "open-operations-exceptions" | "exception-resolution-time" | "operations-escalations", input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "open-operations-exceptions" | "exception-resolution-time" | "operations-escalations";
            cursor?: string | undefined;
        }, cursor: {
            sortAt: number;
            id: string;
        } | null): Promise<{
            rows: OperationsEvidenceRow[];
        }> {
            const visibility = await operationsTaskVisibility(actor, referenceAt),purchase=await workTaskProjectionReadScope(db,actor);
            const cohort = operationsTaskCohort(metric, "t", actor, input.filters, referenceAt);
            const sortColumn = metric === "exception-resolution-time" ? "updated_at" : "due_at";
            const conditions = [visibility.sql, cohort.sql,purchase.where];
            const values: unknown[] = [...visibility.values, ...cohort.values,...purchase.args];
            if (input.query) {
                conditions.push("position(lower(?) in lower(t.title))>0");
                values.push(input.query);
            }
            if (cursor) {
                conditions.push(`(t.${sortColumn},t.id)<(?,?)`);
                values.push(cursor.sortAt, cursor.id);
            }
            const queryValues = metric === "operations-escalations" ? [actor.userId, ...values] : values;
            const kind = purchase.where === 'TRUE' && purchase.args.length === 0 ? openEvidenceKind(SEARCH_KINDS, actor, metric, `_Q${input.query ? 1 : 0}C${cursor ? 1 : 0}`, visibility.sql + cohort.sql + purchase.where) : '';
            if (kind) return { rows: (await nativeOperationsReadAll<OperationsEvidenceRow>(kind, [...queryValues, input.limit + 1], db)).results };
            const fragKind = evidenceFragmentKind(SEARCH_FRAG_KINDS, SEARCH_FRAG_NA_KINDS, actor, metric, `_Q${input.query ? 1 : 0}C${cursor ? 1 : 0}`, visibility.sql + cohort.sql, purchase);
            if (fragKind) return { rows: (await nativeOperationsFragmentReadAll<OperationsEvidenceRow>(fragKind, [...queryValues, input.limit + 1], purchase.where, db)).results };
            return { rows: evidenceFragmentUnavailable() };
        }, async factsReadOperationsEvidence(actor: WorkContext, referenceAt: number, metric: "open-operations-exceptions" | "exception-resolution-time" | "operations-escalations", filters: {
            from: string;
            to: string;
            currency: string;
        }, taskId: string): Promise<{
            row: OperationsEvidenceRow | null;
        }> {
            const visibility = await operationsTaskVisibility(actor, referenceAt),purchase=await workTaskProjectionReadScope(db,actor);
            const cohort = operationsTaskCohort(metric, "t", actor, filters, referenceAt);
            const queryValues = metric === "operations-escalations" ? [actor.userId, ...visibility.values, ...cohort.values,...purchase.args, taskId] : [...visibility.values, ...cohort.values,...purchase.args, taskId];
            const kind = purchase.where === 'TRUE' && purchase.args.length === 0 ? openEvidenceKind(READ_KINDS, actor, metric, '', visibility.sql + cohort.sql + purchase.where) : '';
            if (kind) return { row: await nativeOperationsReadFirst<OperationsEvidenceRow>(kind, queryValues, db) };
            const fragKind = evidenceFragmentKind(READ_FRAG_KINDS, READ_FRAG_NA_KINDS, actor, metric, '', visibility.sql + cohort.sql, purchase);
            if (fragKind) return { row: await nativeOperationsFragmentReadFirst<OperationsEvidenceRow>(fragKind, queryValues, purchase.where, db) };
            return { row: evidenceFragmentUnavailable() };
        } };
}
