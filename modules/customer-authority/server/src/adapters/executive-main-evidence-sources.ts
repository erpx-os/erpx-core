import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { DuplicateReviewEvidenceRow, IdentityChangeEvidenceRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
import {
    nativeOwnerReadAll,
    nativeOwnerReadFirst,
} from './native-owner-read';

/** Owner-planned Executive evidence reads. Search filters and cursors are
 * optional fixed SQL NULLs; point reads bind the Company and row identity. */
export function executiveMainEvidenceSources(db: SqlDatabase) {
    return { async factsSearchDuplicateReviewEvidence(cursor: {
            updatedAt: number;
            id: string;
        } | null, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "duplicate-reviews-pending";
            cursor?: string | undefined;
        }, actor: WorkContext): Promise<{
            rows: DuplicateReviewEvidenceRow[];
        }> {
            const query = input.query || null, at = cursor?.updatedAt ?? null, cursorId = cursor?.id ?? null;
            const rows = (await nativeOwnerReadAll<DuplicateReviewEvidenceRow>(
                'customer_authority_rd_exec_duplicate_search',
                [actor.companyId, query, query, at, at, at, cursorId, input.limit + 1],
                db,
                actor.holdingSlug,
            )).results;
            return { rows };
        }, async factsReadDuplicateReviewEvidence(actor: WorkContext, id: string): Promise<{
            row: DuplicateReviewEvidenceRow | null;
        }> {
            const row = await nativeOwnerReadFirst<DuplicateReviewEvidenceRow>(
                'customer_authority_rd_exec_duplicate_read',
                [actor.companyId, id],
                db,
                actor.holdingSlug,
            );
            return { row };
        }, async factsSearchIdentityChangeEvidence(cursor: {
            at: number;
            id: string;
        } | null, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "identity-change-events";
            cursor?: string | undefined;
        }, actor: WorkContext): Promise<{
            rows: IdentityChangeEvidenceRow[];
        }> {
            const query = input.query || null, at = cursor?.at ?? null, cursorId = cursor?.id ?? null;
            const rows = (await nativeOwnerReadAll<IdentityChangeEvidenceRow>(
                'customer_authority_rd_exec_identity_search',
                [
                    actor.companyId,
                    Date.parse(input.filters.from),
                    Date.parse(input.filters.to) + 86400000,
                    query,
                    query,
                    at,
                    at,
                    at,
                    cursorId,
                    input.limit + 1,
                ],
                db,
                actor.holdingSlug,
            )).results;
            return { rows };
        }, async factsReadIdentityChangeEvidence(actor: WorkContext, filters: {
            from: string;
            to: string;
            currency: string;
        }, id: string): Promise<{
            row: IdentityChangeEvidenceRow | null;
        }> {
            const row = await nativeOwnerReadFirst<IdentityChangeEvidenceRow>(
                'customer_authority_rd_exec_identity_read',
                [actor.companyId, Date.parse(filters.from), Date.parse(filters.to) + 86400000, id],
                db,
                actor.holdingSlug,
            );
            return { row };
        } };
}
