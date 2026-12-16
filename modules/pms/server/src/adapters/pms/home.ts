import "server-only";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../../platform/runtime/server/src/public/runtime";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { readListPageRows } from "@erpx/work-projection-server/public/list-page";
import {homePosts,postView} from '@erpx/collaboration-server/public/social-home';
import { readablePmsHomePosts } from "@erpx/collaboration-server/public/pms-home-read-facts";
import { pmsSourceRecipients } from "@erpx/pms-server/adapters/pms/source";
import type { TaskRow } from "@erpx/pms-server/domain/home";
import { createPmsHomeApplication, type PmsHomeRepository, type PmsTaskPageOptions } from "@erpx/pms-server/application/home";
import { pmsCompanyHistoryAllowed, requirePmsCompanyHistory } from "@erpx/pms-server/adapters/read-purchase-boundary";
import { requirePmsFinancialRead } from "@erpx/pms-server/adapters/property-purchase-boundary";
import { nativePmsReadAll } from "../native-pms-read";
import { nativeHomeMetrics } from "../native-home-metrics/client";
export type { PmsHomeView, PmsHomeTask } from "@erpx/pms-server/domain/home";
const taskFlags = (actor: WorkContext) => [
    hasPermission(actor, "finance.approve"), hasPermission(actor, "pms.cashier"), hasPermission(actor, "pms.approve"), hasPermission(actor, "pms.audit"),
    hasPermission(actor, "pms.frontdesk"), hasPermission(actor, "pms.housekeeping"), hasPermission(actor, "pms.inspect"), hasPermission(actor, "pms.maintenance"),
];
// The mounted axum owner plans and executes the home-task statement from the
// closed permission flags, the mine branch and these ten scope binds; no SQL
// text remains in TypeScript. The page reader orders and cursors the owner
// rows by their page_key/id pair, mirroring the retired list-page wrapper.
function taskBinds(actor: WorkContext, propertyId?: string, selectedLabel?: string) {
    return [actor.userId, actor.companyId, actor.branchId, actor.branchId, propertyId ?? null, propertyId ?? null, actor.userId, actor.assignmentId, selectedLabel ?? null, selectedLabel ?? null];
}
async function homeTaskRows(db: SqlDatabase, actor: WorkContext, mine: boolean, propertyId?: string, selectedLabel?: string): Promise<TaskRow[]> {
    return (await nativePmsReadAll<TaskRow>('pms_rd_home_tasks', [...taskFlags(actor), mine, ...taskBinds(actor, propertyId, selectedLabel)], db)).results;
}
function taskPageSlice(rows: TaskRow[], cursor: { key: string; id: string } | undefined, descending: boolean, limit: number): TaskRow[] {
    const sorted = [...rows].sort((a, b) => a.page_key === b.page_key ? (a.id < b.id ? -1 : a.id > b.id ? 1 : 0) : (a.page_key < b.page_key ? -1 : 1));
    const filtered = cursor ? sorted.filter(row => descending ? (row.page_key < cursor.key || (row.page_key === cursor.key && row.id < cursor.id)) : (row.page_key > cursor.key || (row.page_key === cursor.key && row.id > cursor.id))) : sorted;
    return descending ? filtered.slice(-limit).reverse() : filtered.slice(0, limit);
}
function repository(db: SqlDatabase): PmsHomeRepository {
    return {
        // The mounted axum owner executes the retained statement and returns the
        // complete twelve-field payload. No SQL is planned or run in TypeScript.
        hotelMetrics: (facts: {
            companyId: string;
            branchId: string | null;
            branchId2: string | null;
            propertyId: string | null;
            propertyId2: string | null;
        }) => nativeHomeMetrics({
            companyId: facts.companyId,
            branchId: facts.branchId,
            propertyId: facts.propertyId,
        }).then(results => ({ results: results.map(row => ({ ...row, currency: row.currency ?? "" })) })),
        hotelMoney: (facts: {
            companyId: string;
            branchId: string | null;
            branchId2: string | null;
            companyId2: string;
            branchId3: string | null;
            branchId4: string | null;
            propertyId: string | null;
            propertyId2: string | null;
        }) => nativePmsReadAll<{
            id: string;
            room_revenue: number;
            receivable: number;
            advance: number;
            deposit: number;
        }>('pms_rd_hotel_money', [facts.companyId, facts.branchId, facts.branchId2, facts.companyId2, facts.branchId3, facts.branchId4, facts.propertyId, facts.propertyId2], db),
        hotelSources: (facts: {
            id: string;
            id2: string;
            id3: string;
            metric: "occupancy" | "adr" | "revpar" | "room_revenue";
            businessDate: string;
            metric2: "occupancy" | "adr" | "revpar" | "room_revenue";
            businessDate2: string;
            businessDate3: string;
            metric3: "occupancy" | "adr" | "revpar" | "room_revenue";
            businessDate4: string;
            offset: number;
        }) => nativePmsReadAll<{
            id: string;
            kind: string;
            version: number;
            data_json: string;
        }>('pms_rd_hotel_sources', [facts.id, facts.id2, facts.id3, facts.metric, facts.businessDate, facts.metric2, facts.businessDate2, facts.businessDate3, facts.metric3, facts.businessDate4, facts.offset], db),
        taskPage: (actor, options) => readListPageRows<TaskRow>({ scope: [actor.companyId, actor.branchId, actor.userId, actor.assignmentId, options.propertyId, options.mine, options.label], cursor: options.cursor, limit: options.limit ?? 12 }, async ({ cursor, descending, limit }) => taskPageSlice(await homeTaskRows(db, actor, Boolean(options.mine), options.propertyId, options.label), cursor, descending, limit)), tasks: async (actor) => homeTaskRows(db, actor, false), readablePosts: (actor, loadedIds, now) => readablePmsHomePosts(db, actor, loadedIds, now), counts: (actor, propertyId, mine) => nativePmsReadAll<{
                label: string;
                count: number;
                urgent: number;
        }>('pms_rd_home_task_counts', [...taskFlags(actor), Boolean(mine), ...taskBinds(actor, propertyId)], db), post: (actor, id) => postView(db, actor, id), posts: (actor, options) => homePosts(db, actor, options), recipients: actor => pmsSourceRecipients(db, actor),
    };
}
const application = createPmsHomeApplication({ resource: async (holdingId) => ({ write: repository((await holdingResources(holdingId)).write) }), clock: { now: () => Date.now() }, require: requirePermission, error: (status, code, message) => new ApiError(status, code, message) });
export async function pmsTaskPage(db: SqlDatabase, actor: WorkContext, options: PmsTaskPageOptions = {}) { await requirePmsCompanyHistory(db, actor); return application.pmsTaskPage(repository(db), actor, options); }
export async function pmsOperationalWork(db: SqlDatabase, actor: WorkContext) { if (!await pmsCompanyHistoryAllowed(db, actor)) return []; await requirePmsCompanyHistory(db, actor); return application.pmsOperationalWork(repository(db), actor); }
export async function pmsHotelOverview(db: SqlDatabase, actor: WorkContext, propertyId?: string) { await requirePmsCompanyHistory(db, actor); if (hasPermission(actor, "pms.reports")) await requirePmsCompanyHistory(db, actor, "pms.reports"); return application.pmsHotelOverview(repository(db), actor, propertyId); }
/** Finance-owned source view keeps full accounting/included Hotel licensing and
 * its original Finance plus Hotel-report authority, independent of PMS UI entry. */
export async function pmsFinancialHotelOverview(db: SqlDatabase, actor: WorkContext, propertyId?: string) { await requirePmsFinancialRead(db, actor, true); return application.pmsHotelOverview(repository(db), actor, propertyId); }
export async function pmsHome(actor: WorkContext, options: Parameters<typeof application.pmsHome>[1] = {}) { const db=(await holdingResources(actor.holdingId)).write; await requirePmsCompanyHistory(db, actor); if (hasPermission(actor, "pms.reports")) await requirePmsCompanyHistory(db, actor, "pms.reports"); return application.pmsHome(actor, options); }
export type PmsHome = Awaited<ReturnType<typeof pmsHome>>;
export async function pmsHotelSources(actor: WorkContext, id: string, metric: "occupancy" | "adr" | "revpar" | "room_revenue", businessDate: string, page = 1) { const db=(await holdingResources(actor.holdingId)).write; await requirePmsCompanyHistory(db, actor, metric === "occupancy" ? "pms.read" : "pms.reports"); return application.pmsHotelSources(actor, id, metric, businessDate, page); }
