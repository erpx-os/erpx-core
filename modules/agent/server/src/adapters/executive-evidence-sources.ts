import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { approvedVersionMetric, approvedVersionFields, invocationFields, inputSchema, type ApprovedVersionRow, type InvocationRow, parseCursor } from '@erpx/platform-runtime-server/public/executive/agent-evidence-contract';
import {nativeAgentReadAll,nativeAgentReadFirst} from './native-agent-read';
/** Closed Rust read-plan kinds own the exact search SQL; this adapter only
 * selects the query/cursor variant and supplies positional values. */
export function executiveEvidenceSources(database: SqlDatabase) {
    const db = database;
    return { async searchRows0(actor: WorkContext, input: z.infer<typeof inputSchema>, cursor: ReturnType<typeof parseCursor>): Promise<{
            rows: ApprovedVersionRow[] | InvocationRow[];
            fields: string[];
        }> {
            let rows: ApprovedVersionRow[] | InvocationRow[];
            let fields: string[];
            if (input.metric === approvedVersionMetric) {
                const values: unknown[] = [actor.companyId];
                if (input.query) values.push(input.query, input.query);
                if (cursor) values.push(cursor.createdAt, cursor.createdAt, cursor.id);
                values.push(input.limit + 1);
                const kind = input.query
                    ? cursor ? 'ag_rd_executive_approved_version_rows_query_cursor' : 'ag_rd_executive_approved_version_rows_query'
                    : cursor ? 'ag_rd_executive_approved_version_rows_cursor' : 'ag_rd_executive_approved_version_rows';
                rows = (await nativeAgentReadAll<ApprovedVersionRow>(kind, values, db)).results;
                fields = approvedVersionFields;
            }
            else {
                const values: unknown[] = [actor.companyId, Date.parse(input.filters.from), Date.parse(input.filters.to) + 86400000];
                if (input.query) values.push(input.query, input.query);
                if (cursor) values.push(cursor.createdAt, cursor.createdAt, cursor.id);
                values.push(input.limit + 1);
                const kind = input.query
                    ? cursor ? 'ag_rd_executive_invocation_rows_query_cursor' : 'ag_rd_executive_invocation_rows_query'
                    : cursor ? 'ag_rd_executive_invocation_rows_cursor' : 'ag_rd_executive_invocation_rows';
                rows = (await nativeAgentReadAll<InvocationRow>(kind, values, db)).results;
                fields = invocationFields;
            }
            return { rows, fields };
        }, source1(companyId: string, id: string) {
            return nativeAgentReadFirst<ApprovedVersionRow>('ag_rd_executive_approved_version', [companyId, id], database);
        }, source2(companyId: string, value: number, value2: number, id: string) {
            return nativeAgentReadFirst<InvocationRow>('ag_rd_executive_invocation', [companyId, value, value2, id], database);
        } };
}
