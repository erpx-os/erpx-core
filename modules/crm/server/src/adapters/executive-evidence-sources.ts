import "server-only";
import {crmMetricSource} from "@erpx/crm-server/adapters/metric-purchases";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { inputSchema, type OpportunityRow, parseCursor } from '@erpx/platform-runtime-server/public/executive/crm-evidence-contract';
import {nativeCrmReadAll} from "./native-crm-read";
export function executiveEvidenceSources(database: SqlDatabase) {
    const db = database;
    return { async searchRows0(actor: WorkContext, input: z.infer<typeof inputSchema>, cursor: ReturnType<typeof parseCursor>): Promise<OpportunityRow[]> {
            const purchased=await crmMetricSource(db,actor,"opportunity-pipeline");
            const values: unknown[] = [...purchased.args,actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId, input.filters.currency, input.filters.from, input.filters.to];
            if (input.query) {
                values.push(input.query, input.query, input.query);
            }
            if (cursor) {
                values.push(cursor.closeDate, cursor.closeDate, cursor.id);
            }
            const kind = purchased.args.length === 4
                ? input.query ? cursor ? 'crm_rd_exec_evidence_opportunity_pipeline_enforced_query_cursor' : 'crm_rd_exec_evidence_opportunity_pipeline_enforced_query'
                    : cursor ? 'crm_rd_exec_evidence_opportunity_pipeline_enforced_cursor' : 'crm_rd_exec_evidence_opportunity_pipeline_enforced_default'
                : purchased.args.length === 0
                    ? input.query ? cursor ? 'crm_rd_exec_evidence_opportunity_pipeline_open_query_cursor' : 'crm_rd_exec_evidence_opportunity_pipeline_open_query'
                        : cursor ? 'crm_rd_exec_evidence_opportunity_pipeline_open_cursor' : 'crm_rd_exec_evidence_opportunity_pipeline_open_default'
                    : '';
            return (await nativeCrmReadAll<OpportunityRow>(kind, [...values, input.limit + 1], db)).results;
        } };
}
