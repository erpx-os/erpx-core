import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {assetSourcePredicate} from "@erpx/assets-server/public/record-purchases";
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeAll } from "@erpx/platform-runtime-server/public/native-plan";
import { maintenancePlan } from './finance-record-sources';
type Row = {
    id: string;
    source_kind: string;
    title: string;
    branch_id: string;
    department_id: string | null;
    status: string;
    version: number;
    due_at: number;
    owner_name: string | null;
};
/** Closed dispatch over the two asset-source predicates. Both predicates come
 * only from `assetSourcePredicate` for the same actor, so their shapes move
 * together: TRUE/FALSE with no binds, or the eight-bind scope predicate whose
 * purchase arm is TRUE under shadow and the clock EXISTS under enforcement.
 * Any other shape plans kind '' and fails closed in the plan transport. */
const calendarFactsKind = (work: { where: string; args: readonly unknown[] }, plan: { where: string; args: readonly unknown[] }): string => {
    if (work.where === 'TRUE' && plan.where === 'TRUE' && work.args.length === 0 && plan.args.length === 0) return 'maintenance_rd_calendar_facts_true';
    if (work.where === 'FALSE' && plan.where === 'FALSE' && work.args.length === 0 && plan.args.length === 0) return 'maintenance_rd_calendar_facts_false';
    if (work.args.length === 8 && plan.args.length === 8) {
        const workClock = work.where.includes('asset_source_clock'), planClock = plan.where.includes('asset_source_clock');
        if (workClock && planClock) return 'maintenance_rd_calendar_facts_enforced';
        if (!workClock && !planClock && work.where.endsWith('AND TRUE') && plan.where.endsWith('AND TRUE')) return 'maintenance_rd_calendar_facts_shadow';
    }
    return '';
};
/** Native calendar facts read. The owner registry resolves each closed
 * predicate-shape kind to the exact statement the retired TypeScript
 * composition rendered; this module composes no SQL and keeps the retired
 * bind order (facts, work predicate binds, plan predicate binds, limit). */
export function calendarMaintenanceMaintenanceFacts(db: SqlDatabase,actor?:WorkContext) {
    return { read1: async (facts: {
            value1: string;
            value2: string | null;
            value3: string | null;
            value4: string;
            value5: number;
            value6: number;
            value7: "mine" | "team";
            value8: string;
            value9: string | null;
            value10: string;
            value11: number;
        }) => {
            const work=actor?await assetSourcePredicate(db,actor,"s","maintenance_work"):{where:"TRUE",args:[]},plan=actor?await assetSourcePredicate(db,actor,"s","maintenance_plan"):{where:"TRUE",args:[]};
            return (await executeNativeAll<Row>(db, await maintenancePlan(calendarFactsKind(work,plan),[facts.value1, facts.value2, facts.value2, facts.value3, facts.value3, facts.value4, facts.value5, facts.value6, facts.value7, facts.value8, facts.value8, facts.value9, facts.value9, facts.value10, facts.value10,...work.args,...plan.args, facts.value11],'read',actor))).results;
        } };
}
