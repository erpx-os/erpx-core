import { parseGuestAccountJson } from "@erpx/identity-access-ui/lib/guest-account-compat";
import type { Snapshot } from "@erpx/pms-server/domain/pms";
import { executePms } from "@erpx/pms-ui/lib/pms-engine";
import type { Clock } from "@erpx/platform-shared-server/application/ports";
import type { BookingPaymentRow } from "@erpx/pms-server/public/pms-booking";
type PmsProviderRows<Row> = {
    results: Row[];
};
export type PmsBookingRefundUnit = {
    readPmsBookingPayments(facts: {
        paymentId: string;
        id: string;
    }): Promise<BookingPaymentRow | null>;
    readPmsBookingRefundRequests(facts: {
        requestId: `${string}-${string}-${string}-${string}-${string}`;
    }): Promise<Request | null>;
    readPmsBookingAllocations(facts: {
        paymentId: string;
    }): Promise<PmsProviderRows<{
        stay_id: string;
        guest_account_id: string;
        entry_id: string;
        amount_minor: number;
    }>>;
    readPmsBookingRefundRequests2(facts: {
        paymentId: string;
    }): Promise<PmsProviderRows<{
        amount_minor: number;
        allocations_json: string;
    }>>;
    insertPmsBookingRefundRequests(facts: {
        requestId: `${string}-${string}-${string}-${string}-${string}`;
        paymentId: string;
        amount: number;
        fact3: string;
        reason: string;
        requestedBy: string;
        now: number;
        now2: number;
    }): Promise<PmsProviderRows<Record<string, unknown>>>;
    updatePmsBookingPayments(facts: {
        now: number;
        now2: number;
        paymentId: string;
    }): Promise<PmsProviderRows<Record<string, unknown>>>;
    persist(arg0: Snapshot, arg1: Map<string, string>): Promise<void>;
};
type PmsBookingRefundPorts = {
    clock: Clock;
    uuid(): `${string}-${string}-${string}-${string}-${string}`;
    error(status: number, code: string, message: string): Error;
};
type Part = {
    stayId: string;
    guestAccountId: string;
    entryId: string;
    amount: number;
};
export type Request = {
    id: string;
    payment_id: string;
    amount_minor: number;
    allocations_json: string;
    reason: string;
    requested_by: string;
    approved_by: string | null;
    provider_id: string | null;
    state: string;
    generation: number;
    legacy_review?: boolean;
};
export function createPmsBookingRefund(ports: PmsBookingRefundPorts) {
    const providerActor = (now: number) => ({ userId: 'system:stripe', now, uuid: ports.uuid, independent: () => false });
    /** Called while the Property lock is held. Reserve original receipts before another command can consume them. */
    async function requestBookingRefund(tx: PmsBookingRefundUnit, s: Snapshot, paymentId: string, wanted: Array<{
        stayId: string;
        amount: number;
    }>, reason: string, requestedBy: string, now = ports.clock.now(), requestId = ports.uuid()) {
        const payment = await tx.readPmsBookingPayments({ paymentId: paymentId, id: s.property.id });
        if (!payment || !['confirmed', 'cancelled'].includes(payment.status))
            throw ports.error(409, 'PMS_REFUND_NOT_AVAILABLE', 'Choose a confirmed original payment');
        const prior = await tx.readPmsBookingRefundRequests({ requestId: requestId });
        if (prior) {
            const old = parseGuestAccountJson(prior.allocations_json) as Part[];
            if (prior.payment_id !== paymentId || prior.reason !== reason || prior.requested_by !== requestedBy || JSON.stringify(old.map(p => ({ stayId: p.stayId, amount: p.amount }))) !== JSON.stringify(wanted))
                throw ports.error(409, 'PMS_REFUND_KEY_REUSED', 'Use a new refund request key');
            return prior;
        }
        const sources = (await tx.readPmsBookingAllocations({ paymentId: paymentId })).results;
        const previous = (await tx.readPmsBookingRefundRequests2({ paymentId: paymentId })).results;
        const used = previous.flatMap(r => parseGuestAccountJson(r.allocations_json) as Part[]);
        const parts: Part[] = [];
        for (const selection of wanted) {
            if (!Number.isSafeInteger(selection.amount) || selection.amount <= 0)
                throw ports.error(422, 'PMS_REFUND_INPUT', 'Enter a positive amount');
            const source = sources.find(p => p.stay_id === selection.stayId);
            const consumed = used.filter(p => p.stayId === selection.stayId).reduce((n, p) => n + p.amount, 0) + parts.filter(p => p.stayId === selection.stayId).reduce((n, p) => n + p.amount, 0);
            if (!source || selection.amount > Number(source.amount_minor) - consumed)
                throw ports.error(409, 'PMS_REFUND_EXCEEDS_PAYMENT', 'Refund exceeds the remaining original receipt');
            parts.push({ stayId: source.stay_id, guestAccountId: source.guest_account_id, entryId: source.entry_id, amount: selection.amount });
        }
        const amount = parts.reduce((n, p) => n + p.amount, 0);
        if (!amount || previous.reduce((n, p) => n + Number(p.amount_minor), 0) + amount > Number(payment.amount_minor))
            throw ports.error(409, 'PMS_REFUND_EXCEEDS_PAYMENT', 'Cumulative refunds exceed the payment');
        const before = new Map(s.records.map(r => [r.id, JSON.stringify(r)]));
        for (const part of parts)
            executePms(s, 'payment.refund_reserve', { guestAccountId: part.guestAccountId, amount: part.amount, sourceEntryId: part.entryId }, providerActor(now));
        await tx.persist(s, before);
        await tx.insertPmsBookingRefundRequests({ requestId: requestId, paymentId: paymentId, amount: amount, fact3: JSON.stringify(parts), reason: reason, requestedBy: requestedBy, now: now, now2: now });
        await tx.updatePmsBookingPayments({ now: now, now2: now, paymentId: paymentId });
        return { id: requestId, state: 'requested' as const, amount_minor: amount };
    }
    return { requestBookingRefund };
}
