import 'server-only';
import { headers } from 'next/headers';
import { randomUUID } from 'node:crypto';
import { type Snapshot } from "@erpx/pms-server/public/rules/pms";
import { persist, type BookingPaymentRow } from "@erpx/pms-server/public/pms-booking";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase, TransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeRefundFinanceCommand, nativeRefundSettleCommand } from "@erpx/pms-server/adapters/native-refund-command";
import { createPmsBookingRefund, type PmsBookingRefundUnit, type Request } from "@erpx/pms-server/application/pms-booking-refunds";
import { nativePmsOwnerWrite } from "@erpx/pms-ui/public/native-pms";
import { nativePmsLockFirst, nativePmsReadAll, nativePmsReadFirst } from "./native-pms-read";
function unit(db: SqlDatabase, _whole?: TransactionalSqlDatabase, companyId = ''): PmsBookingRefundUnit {
        const write = (kind: string, values: unknown[]): any => nativePmsOwnerWrite(companyId, kind, values);
    void _whole;
    return {
        readPmsBookingPayments: (facts: {
            paymentId: string;
            id: string;
        }) => nativePmsLockFirst<BookingPaymentRow>('pms_lock_booking_payment_property', [facts.paymentId, facts.id], db),
        readPmsBookingRefundRequests: (facts: {
            requestId: `${string}-${string}-${string}-${string}-${string}`;
        }) => nativePmsReadFirst<Request>('pms_rd_refund_by_id', [facts.requestId], db),
        readPmsBookingAllocations: (facts: {
            paymentId: string;
        }) => nativePmsReadAll<{
            stay_id: string;
            guest_account_id: string;
            entry_id: string;
            amount_minor: number;
        }>('pms_rd_booking_allocations', [facts.paymentId], db),
        readPmsBookingRefundRequests2: (facts: {
            paymentId: string;
        }) => nativePmsReadAll<{
            amount_minor: number;
            allocations_json: string;
        }>('pms_rd_refund_request_allocations', [facts.paymentId], db),
        insertPmsBookingRefundRequests: (facts: {
            requestId: `${string}-${string}-${string}-${string}-${string}`;
            paymentId: string;
            amount: number;
            fact3: string;
            reason: string;
            requestedBy: string;
            now: number;
            now2: number;
        }) => write('pms_w009', [facts.requestId, facts.paymentId, facts.amount, facts.fact3, facts.reason, facts.requestedBy, facts.now, facts.now2]),
        updatePmsBookingPayments: (facts: {
            now: number;
            now2: number;
            paymentId: string;
        }) => write('pms_w010', [facts.now, facts.now2, facts.paymentId]),
        persist: (arg0: Snapshot, arg1: Map<string, string>) => persist(db, arg0, arg1),
    };
}
const application = createPmsBookingRefund({ clock: { now: () => Date.now() }, uuid: randomUUID, error: (status, code, message) => new ApiError(status, code, message) });
export function requestBookingRefund(tx: SqlDatabase, s: Snapshot, paymentId: string, wanted: Array<{
    stayId: string;
    amount: number;
}>, reason: string, requestedBy: string, now = Date.now(), requestId = randomUUID()) { return application.requestBookingRefund(unit(tx, undefined), s, paymentId, wanted, reason, requestedBy, now, requestId); }
export async function bookingRefundsForFinance(actor: WorkContext) { requirePermission(actor, 'finance.read'); if (actor.branchId || actor.departmentId) return []; return nativeRefundFinanceCommand(await headers(), actor.holdingId); }
export function processBookingRefund(_db: TransactionalSqlDatabase, incoming: Pick<Headers, 'get'>, holdingId: string, id: string, now = Date.now()) { void _db; return nativeRefundSettleCommand(incoming, holdingId, id, now); }
