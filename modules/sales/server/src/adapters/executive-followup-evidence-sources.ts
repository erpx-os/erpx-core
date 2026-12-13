import "server-only";
import {salesFollowupMetricSource} from "@erpx/sales-server/adapters/metric-purchases";
import {nativeSalesReadRows} from './native-sales-read';
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { inputSchema, type FollowupRow, parseFollowupCursor } from '@erpx/platform-runtime-server/public/executive/crm-evidence-contract';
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
