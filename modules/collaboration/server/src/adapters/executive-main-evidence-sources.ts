import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { socialPostScope } from "@erpx/collaboration-server/public/social-source-policy";
import type { SocialActivityEvent } from "@erpx/collaboration-server/domain/social-activity";
import { nativeOwnerReadAll, nativeOwnerReadFirst } from "./native-owner-read";
export function executiveMainEvidenceSources(db: SqlDatabase) {
    return { async factsSearchSocialActivityEvidence(actor: WorkContext, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "collaboration-thread-activity";
            cursor?: string | undefined;
        }, cursor: {
            at: number;
            id: string;
        } | null): Promise<{
            rows: SocialActivityEvent[];
        }> {
            const scope = await socialPostScope(actor);
            const kind = `social_activity_evidence_search_q${input.query ? 1 : 0}c${cursor ? 1 : 0}`;
            const values: unknown[] = [...scope.bindings, Date.parse(input.filters.from), Date.parse(input.filters.to) + 86400000, ...(input.query ? [input.query] : []), ...(cursor ? [cursor.at, cursor.id] : []), input.limit + 1];
            const rows = (await nativeOwnerReadAll<SocialActivityEvent>(db, actor.companyId, kind, values, { runtimePredicate: `scope:${actor.departmentId?'department':'branch'}:${actor.assignmentId?1:0}` })).results;
            return { rows };
        }, async factsReadSocialActivityEvidence(actor: WorkContext, recordId: string, filters: {
            from: string;
            to: string;
            currency: string;
        }): Promise<{
            row: SocialActivityEvent | null;
        }> {
            const scope = await socialPostScope(actor);
            const row = await nativeOwnerReadFirst<SocialActivityEvent>(db, actor.companyId, 'social_activity_evidence_read', [...scope.bindings, recordId, Date.parse(filters.from), Date.parse(filters.to) + 86400000], undefined, { runtimePredicate: `scope:${actor.departmentId?'department':'branch'}:${actor.assignmentId?1:0}` });
            return { row };
        } };
}
