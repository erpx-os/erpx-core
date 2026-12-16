import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { inputSchema, type TalentEvidenceRow, parseCursor, utcRange } from '@erpx/platform-runtime-server/public/executive/talent-evidence-contract';
import { nativeTalentEvidenceSearch } from "./native-talent-exec";
/**
 * Evidence list search over the mounted native owner route. The axum
 * evidence router executes the owner-authored variant for the metric,
 * mode, query and cursor shape and returns the complete rows; no
 * statement is planned or executed here and no TypeScript fallback
 * remains. The retained repository signature keeps the caller database
 * parameter for composition compatibility; the read itself is
 * owner-local behind the route.
 */
export function executiveEvidenceSources(_database: SqlDatabase) {
    return { async searchRows0(actor: WorkContext, input: z.infer<typeof inputSchema>, cursor: ReturnType<typeof parseCursor>): Promise<TalentEvidenceRow[]> {
            const range = input.metric === "application-stage-counts" ? utcRange(input.filters) : undefined;
            const rows = await nativeTalentEvidenceSearch(actor, {
                metric: input.metric,
                query: input.query || undefined,
                cursor: cursor ?? undefined,
                range,
                limit: input.limit,
            });
            return rows as unknown as TalentEvidenceRow[];
        } };
}
