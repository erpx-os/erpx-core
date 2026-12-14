import "server-only";
import {salesFollowupMetricSource} from "@erpx/sales-server/adapters/metric-purchases";
import {followupProjectionScope,requireFollowupPurchasedRead} from './followup-purchases';
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {Row} from '@erpx/commerce-server/public/commerce';
import {nativeSalesReadRows} from './native-sales-read';
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { inputSchema, type FollowupRow, parseFollowupCursor } from '@erpx/platform-runtime-server/public/executive/crm-evidence-contract';
/** Owner-local single evidence row: the purchased-read gate runs first
 * (exactly as the retired followups evidence export did), then the native
 * owner executes the registered evidence statement (read-execute, LIMIT 1)
 * for the actor's purchase-scope variant. The executive caller opens its own
 * autocommit handle and writes nothing on it before this read, so pool
 * execution observes the same committed state. No TypeScript SQL remains. */
export async function customerFollowupEvidenceRow(a: WorkContext, id: string, from: string, to: string, beforeDate: string, db: SqlDatabase): Promise<Row | null> {
    await requireFollowupPurchasedRead(db, a, { kind: 'followup', id });
    const purchase = await followupProjectionScope(db, a, 'c');
    const kind = purchase.args.length ? (hasPermission(a, 'commerce.read') ? 'sales_rd_followup_evidence_purchase_read' : 'sales_rd_followup_evidence_purchase_deny') : 'sales_rd_followup_evidence_true';
    const args = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];
    return (await nativeSalesReadRows<Row>(kind, [...args, ...purchase.args, id, from, to, beforeDate]))[0] ?? null;
}
export function executiveFollowupEvidenceSources(db: SqlDatabase) {
    return { async searchRows1(actor: WorkContext, input: z.infer<typeof inputSchema>, cursor: ReturnType<typeof parseFollowupCursor>, referenceDate: string): Promise<FollowupRow[]> {
            // Owner-local executive search read: salesFollowupMetricSource still runs first
            // (history gate and enforced bind tuple unchanged; it plans and executes
            // nothing for the retired metric fragment kinds); its empty args select the
            // projection variant, otherwise the source variant, exactly as the scope
            // helper does in followups.ts.
            // The native owner executes the registered statement (read-execute) for each
            // query/cursor variant; the final LIMIT bind is input.limit + 1 and the input
            // schema caps limit at 50, so at most 51 rows return. The executive caller
            // records its audit access via native HTTP only after these rows return, so
            // pool execution observes the same committed state. No TypeScript SQL remains.
            const purchased=await salesFollowupMetricSource(db,actor);
            const kind=(purchased.args.length?'sales_rd_executive_search_source':'sales_rd_executive_search_projection')+(input.query?'_query':'')+(cursor?'_cursor':'');
            const values: unknown[] = [...purchased.args,actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId, input.filters.from, input.filters.to, referenceDate];
            if (input.query) {
                values.push(input.query, input.query, input.query);
            }
            if (cursor) {
                values.push(cursor.dueDate, cursor.dueDate, cursor.id);
            }
            values.push(input.limit + 1);
            return nativeSalesReadRows<FollowupRow>(kind,values);
        } };
}
