import "server-only";
import { type Filters } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { SupplierBillEvidenceRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
import {nativeProcurementReadAll} from './native-procurement-read';
async function supplierBillEvidenceRows(db: SqlDatabase, actor: WorkContext, filters: Filters, query: string, cursor?: {
    invoiceDate: string;
    id: string;
}, limit = 25, recordId?: string) {
    const values = supplierBillValues(actor, filters, query, cursor, recordId);
    const kind = recordId ? 'procurement_rd_exec_evidence_supplier_bill_record' : query ? (cursor ? 'procurement_rd_exec_evidence_supplier_bill_query_cursor' : 'procurement_rd_exec_evidence_supplier_bill_query') : cursor ? 'procurement_rd_exec_evidence_supplier_bill_cursor' : 'procurement_rd_exec_evidence_supplier_bill_base';
    return (await nativeProcurementReadAll<SupplierBillEvidenceRow>(kind, [...values, recordId ? 1 : limit + 1], db)).results;
}
/** Positional binds for the Rust-planned evidence kinds. The retired
 * TypeScript conditions never reached the wire: each Rust statement embeds
 * the scope, exception predicate, search and cursor conditions itself, in
 * this exact bind order. */
function supplierBillValues(actor: WorkContext, filters: Filters, query: string, cursor?: {
    invoiceDate: string;
    id: string;
}, recordId?: string) {
    const values: unknown[] = [actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId, filters.from, filters.to, filters.currency];
    if (query) {
        values.push(query);
    }
    if (cursor) {
        values.push(cursor.invoiceDate, cursor.id);
    }
    if (recordId) {
        values.push(recordId);
    }
    return values;
}
export function executiveMainEvidenceSources(db: SqlDatabase) { return { async factsSearchSupplierBillEvidence(actor: WorkContext, input: {
        filters: {
            from: string;
            to: string;
            currency: string;
        };
        query: string;
        limit: number;
        metric: "invoice-match-exceptions";
        cursor?: string | undefined;
    }, cursor: {
        invoiceDate: string;
        id: string;
    } | null): Promise<{
        rows: SupplierBillEvidenceRow[];
    }> { const rows = await supplierBillEvidenceRows(db, actor, input.filters, input.query, cursor ?? undefined, input.limit); return { rows }; }, async factsReadSupplierBillEvidence(actor: WorkContext, filters: {
        from: string;
        to: string;
        currency: string;
    }, recordId: string): Promise<{
        latest: SupplierBillEvidenceRow;
    }> { const [latest] = await supplierBillEvidenceRows(db, actor, filters, "", undefined, 1, recordId); return { latest }; } }; }
