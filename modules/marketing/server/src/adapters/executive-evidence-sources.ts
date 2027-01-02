import "server-only";
import {marketingMetricSource} from "@erpx/marketing-server/adapters/metric-purchases";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { inputSchema, type CandidateCursor, type EventCursor, type MarketingEvidenceRow, parseCursor, timeRange } from '@erpx/platform-runtime-server/public/executive/marketing-evidence-contract';
import { nativeMarketingReadAll, type NativeMarketingReadScope } from "./native-marketing-read";
export function executiveEvidenceSources(database: SqlDatabase) {
    const db = database;
    return { async searchRows0(actor: WorkContext, input: z.infer<typeof inputSchema>, cursor: ReturnType<typeof parseCursor>, query: string): Promise<MarketingEvidenceRow[]> {
            const purchased=await marketingMetricSource(db,actor,input.metric);
            const enforced = purchased.enforced;
            let rows: MarketingEvidenceRow[];
            if (input.metric === "marketing-lead-candidates") {
                const scope: NativeMarketingReadScope = {companyId:actor.companyId, branchId:actor.branchId, departmentId:actor.departmentId, version:input.limit+1, userId:actor.userId, assignmentId:actor.assignmentId, permissions:actor.iam?.permissions,
                    ...(enforced ? {assignmentId:actor.assignmentId, userId:actor.userId, role:actor.role} : {}),
                    ...(query ? {assetId:query} : {}),
                    ...(cursor ? {campaignId:(cursor as CandidateCursor).name, recordId:(cursor as CandidateCursor).id} : {})};
                const kind = enforced
                    ? query ? cursor ? 'marketing-evidence-search-candidate-enforced-query-cursor' : 'marketing-evidence-search-candidate-enforced-query'
                        : cursor ? 'marketing-evidence-search-candidate-enforced-cursor' : 'marketing-evidence-search-candidate-enforced-default'
                    : !purchased.enforced
                        ? query ? cursor ? 'marketing-evidence-search-candidate-open-query-cursor' : 'marketing-evidence-search-candidate-open-query'
                            : cursor ? 'marketing-evidence-search-candidate-open-cursor' : 'marketing-evidence-search-candidate-open-default'
                        : '';
                rows = (await nativeMarketingReadAll<MarketingEvidenceRow>(kind, scope, db)).results;
            }
            else {
                const range = timeRange(input.filters);
                const scope: NativeMarketingReadScope = {companyId:actor.companyId, branchId:actor.branchId, departmentId:actor.departmentId, version:input.limit+1, userId:actor.userId, assignmentId:actor.assignmentId, permissions:actor.iam?.permissions, commandId:String(range.from), operation:String(range.toExclusive),
                    ...(enforced ? {assignmentId:actor.assignmentId, userId:actor.userId, role:actor.role} : {}),
                    ...(query ? {assetId:query} : {}),
                    ...(cursor ? {actorId:String((cursor as EventCursor).createdAt), recordId:(cursor as EventCursor).id} : {})};
                const kind = enforced
                    ? query ? cursor ? 'marketing-evidence-search-event-enforced-query-cursor' : 'marketing-evidence-search-event-enforced-query'
                        : cursor ? 'marketing-evidence-search-event-enforced-cursor' : 'marketing-evidence-search-event-enforced-default'
                    : !purchased.enforced
                        ? query ? cursor ? 'marketing-evidence-search-event-open-query-cursor' : 'marketing-evidence-search-event-open-query'
                            : cursor ? 'marketing-evidence-search-event-open-cursor' : 'marketing-evidence-search-event-open-default'
                        : '';
                rows = (await nativeMarketingReadAll<MarketingEvidenceRow>(kind, scope, db)).results;
            }
            return rows;
        } };
}
