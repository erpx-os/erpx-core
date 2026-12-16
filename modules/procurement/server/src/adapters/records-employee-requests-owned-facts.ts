import type { SqlDatabase, SqlResult } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeProcurementStatement } from '@erpx/procurement-ui/public/native/native-procurement-command';
import {nativeProcurementReadAll,nativeProcurementReadFirst} from "./native-procurement-read";
export function EmployeeRequestsProcurementOwnedFacts(database: SqlDatabase) {
    /** Owner-native active-quotation count. The statement is planned by the
     * Procurement command-plan (`RD_ACTIVE_QUOTATION_COUNT`) and executed on
     * the caller's open unit; this module carries no SQL for these reads. */
    const activeQuotationCount = (requestId: string): Promise<Record<string, unknown> | null> =>
        nativeProcurementReadFirst<{ n: number }>('procurement_rd_active_quotation_count', [requestId], database)
            // The consumer port declares the scalar `.first('n')` shape as a
            // Record; keep that port type and the original scalar runtime value.
            .then(row => (row?.n ?? null) as unknown as Record<string, unknown> | null);
    /** Owner-native request allocations. The statement is planned by the
     * Procurement command-plan (`RD_REQUEST_ALLOCATIONS`) and executed on the
     * caller's open unit; this module carries no SQL for these reads. */
    const requestAllocations = (requestId: string): Promise<SqlResult<{ ordinal: number; allocated_milli: number }>> =>
        nativeProcurementReadAll<{ ordinal: number; allocated_milli: number }>('procurement_rd_request_allocations', [requestId], database);
    /** Owner-native request-order link. The statement is planned by the
     * Procurement command-plan (`RD_REQUEST_ORDER_LINK`) and executed on the
     * caller's open unit; this module carries no SQL for these reads. */
    const requestOrderLink = <T>(requestId: string, orderId: string): Promise<T | null> =>
        nativeProcurementReadFirst<T>('procurement_rd_request_order_link', [requestId, orderId], database);
    /** Owner-native ordered-quotation lookup. The statement is planned by the
     * Procurement command-plan (`RD_EMPLOYEE_REQUEST_ORDERED_QUOTATION`) and
     * executed on the caller's open unit; this module carries no SQL. */
    const orderedQuotation = (requestId: string, purchaseOrderId: string): Promise<{ id: string; order_id: string | null } | null> =>
        nativeProcurementReadFirst<{ id: string; order_id: string | null }>('procurement_rd_employee_request_ordered_quotation', [requestId, purchaseOrderId], database);
    /** Owner-native approved handoff-quotation lookup. The statement is planned
     * by the Procurement command-plan (`RD_HANDOFF_APPROVED_QUOTATION`) and
     * executed on the caller's open unit; this module carries no SQL. */
    const handoffApprovedQuotation = (requestId: string, rfqId: string): Promise<{ id: string } | null> =>
        nativeProcurementReadFirst<{ id: string }>('procurement_rd_handoff_approved_quotation', [requestId, rfqId], database);
    return { readActOnEmployeeRequestAllocations(id: string) { return requestAllocations(id); },
        readActOnEmployeeRequestQuotationCount(id: string) { return activeQuotationCount(id); },
        readActOnEmployeeRequestQuotation(id: string, purchaseOrderId: string) { return orderedQuotation(id, purchaseOrderId); },
        readActOnEmployeeRequestLinked(id: string, purchaseOrderId: string) { return requestOrderLink<Record<string, unknown>>(id, purchaseOrderId); },
        stageActOnEmployeeRequestEffect2(id: string, purchaseOrderId: string, value: string | null, version: number, evidence_version: number, userId: string, now: number) { return nativeProcurementStatement('procurement_stmt_21', { now: Date.now() }).bind(id, purchaseOrderId, value, version, evidence_version, userId, now); },
        readPrepareRequestOrderHandoffQuotation(requestId: string, rfqId: string) { return handoffApprovedQuotation(requestId, rfqId); },
        readPrepareRequestOrderHandoffActiveQuotationCount(requestId: string) { return activeQuotationCount(requestId); },
        readPrepareRequestOrderHandoffExistingLink(requestId: string, orderId: string) {
            return requestOrderLink<{ request_id: string }>(requestId, orderId);
        },
        stagePrepareRequestOrderHandoffEffect2(id: string, orderId: string, value: string | null, version: number, evidence_version: number, userId: string, now: number) { return nativeProcurementStatement('procurement_stmt_21', { now: Date.now() }).bind(id, orderId, value, version, evidence_version, userId, now); },
        readRequestQuotationSourceAllocated(id: string) { return requestAllocations(id); } };
}
