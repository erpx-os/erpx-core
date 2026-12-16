import {requireFinanceMetricPurchase} from "@erpx/finance-server/adapters/source-purchases";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { InvoiceEvidenceRow, CloseBlockerEvidenceRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
import {nativeFinanceReadAll, nativeFinanceReadFirst} from './native-finance-read';
export function executiveMainEvidenceSources(db: SqlDatabase) {
    return { async factsSearchFinanceEvidence(type: {
            kind: string;
            statuses: string[];
        }, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "receivables" | "payables" | "invoiced-sales";
            cursor?: string | undefined;
        }, actor: WorkContext, cursor: {
            invoiceDate: string;
            id: string;
        } | null): Promise<{
            rows: InvoiceEvidenceRow[];
        }> {
            await requireFinanceMetricPurchase(db,actor,input.metric);
            const query = input.query || null;
            const rows = (await nativeFinanceReadAll<InvoiceEvidenceRow>('finance_rd_executive_invoice_evidence_search', [
                actor.companyId, type.kind, input.filters.currency, input.filters.from, input.filters.to,
                type.statuses.join(','), query, query,
                cursor ? 'cursor' : null, cursor?.invoiceDate ?? null, cursor?.id ?? null,
                input.limit + 1,
            ], db)).results;
            return { rows };
        }, async factsReadFinanceEvidence(type: {
            kind: string;
            statuses: string[];
        }, recordId: string, actor: WorkContext, filters: {
            from: string;
            to: string;
            currency: string;
        }): Promise<{
            row: (InvoiceEvidenceRow & {
                subtotal_minor: string;
                tax_minor: string;
                posted_at: number | null;
                party_name: string;
            }) | null;
        }> {
            await requireFinanceMetricPurchase(db,actor,type.kind==="payable"?"payables":"receivables");
            const row = await nativeFinanceReadFirst<InvoiceEvidenceRow & {
                subtotal_minor: string;
                tax_minor: string;
                posted_at: number | null;
                party_name: string;
            }>('finance_rd_executive_invoice_evidence_point', [
                recordId, actor.companyId, type.kind, filters.currency, filters.from, filters.to,
                type.statuses.join(','),
            ], db);
            return { row };
        }, async factsSearchCloseBlockerEvidence(cursor: {
            endDate: string;
            checkKey: string;
            id: string;
        } | null, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "close-blockers";
            cursor?: string | undefined;
        }, actor: WorkContext): Promise<{
            rows: CloseBlockerEvidenceRow[];
        }> {
            await requireFinanceMetricPurchase(db,actor,"close-blockers");
            const query = input.query || null;
            const rows = (await nativeFinanceReadAll<CloseBlockerEvidenceRow>('finance_rd_executive_close_blocker_search', [
                actor.companyId, actor.companyId, input.filters.from, input.filters.to,
                query, query,
                cursor ? 'cursor' : null,
                cursor?.endDate ?? null, cursor?.endDate ?? null,
                cursor?.checkKey ?? null, cursor?.checkKey ?? null,
                cursor?.id ?? null,
                input.limit + 1,
            ], db)).results;
            return { rows };
        }, async factsReadCloseBlockerEvidence(actor: WorkContext, filters: {
            from: string;
            to: string;
            currency: string;
        }, id: string): Promise<{
            row: CloseBlockerEvidenceRow | null;
        }> {
            await requireFinanceMetricPurchase(db,actor,"close-blockers");
            const row = await nativeFinanceReadFirst<CloseBlockerEvidenceRow>('finance_rd_executive_close_blocker_point', [
                actor.companyId, actor.companyId, filters.from, filters.to, id,
            ], db);
            return { row };
        } };
}
