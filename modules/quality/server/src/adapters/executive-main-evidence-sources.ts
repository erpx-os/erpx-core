import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { getQualityHold } from "@erpx/quality-server/public/quality";
import { nativeQualityPlanAll,nativeQualityPlanFirst } from "./native-quality-read";
import { QualityInspectionRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
export function executiveMainEvidenceSources(db: SqlDatabase) {
    return { async factsSearchQualityHoldEvidence(releases: boolean, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "quality-holds" | "quality-releases" | "inspection-pass-rate";
            cursor?: string | undefined;
        }, actor: WorkContext, cursor: {
            createdAt: number;
            id: string;
        } | null): Promise<{
            rows: QualityInspectionRow[];
        }> {
            const values: unknown[] = [actor.companyId, actor.branchId, actor.branchId];
            if (releases) {
                values.push(Date.parse(input.filters.from), Date.parse(input.filters.to) + 86400000);
            }
            if (input.query) {
                values.push(input.query, input.query);
            }
            if (cursor) {
                values.push(cursor.createdAt, cursor.id);
            }
            values.push(input.limit + 1);
            const kind = releases
                ? input.query ? cursor ? "quality_rd_exec_evidence_quality_releases_query_cursor" : "quality_rd_exec_evidence_quality_releases_query"
                    : cursor ? "quality_rd_exec_evidence_quality_releases_cursor" : "quality_rd_exec_evidence_quality_releases_default"
                : input.query ? cursor ? "quality_rd_exec_evidence_quality_holds_query_cursor" : "quality_rd_exec_evidence_quality_holds_query"
                    : cursor ? "quality_rd_exec_evidence_quality_holds_cursor" : "quality_rd_exec_evidence_quality_holds_default";
            const rows = (await nativeQualityPlanAll<QualityInspectionRow>(kind, values, db)).results;
            return { rows };
        }, async factsReadQualityInspectionEvidence(recordId: string, actor: WorkContext, filters: {
            from: string;
            to: string;
            currency: string;
        }): Promise<{
            row: (QualityInspectionRow & {
                evidence: string;
                inspected_by: string;
            }) | null;
        }> {
            const parent = await nativeQualityPlanFirst<{hold_id: string}>("quality_rd_hold_evidence_parent", [recordId, actor.companyId, actor.branchId, actor.branchId, Date.parse(filters.from), Date.parse(filters.to) + 86400000], db);
            if (!parent)
                throw new ApiError(404, "EVIDENCE_NOT_FOUND", "This source record is unavailable in the selected role, scope or filters.");
            await getQualityHold(actor, parent.hold_id);
            const row = await nativeQualityPlanFirst<QualityInspectionRow & {evidence: string;inspected_by: string;}>("quality_rd_inspection_evidence", [recordId, parent.hold_id, actor.companyId, actor.branchId, actor.branchId, Date.parse(filters.from), Date.parse(filters.to) + 86400000], db);
            return { row };
        } };
}
