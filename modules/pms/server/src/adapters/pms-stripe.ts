import { assertPmsProviderAuthority } from "@erpx/pms-server/adapters/provider-authority";
import 'server-only';
import { createHash, randomUUID } from 'node:crypto';
import { type Snapshot } from "@erpx/pms-server/public/rules/pms";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {snapshotMoney} from '@erpx/finance-server/public/company-money';
import { bookingSnapshot, persist } from "@erpx/pms-server/public/pms-booking";
import { effects as persistEffects, persistPmsRecords } from "../public/pms";
import { verifiedStripePaymentTime } from "@erpx/pos-server/public/stripe-payment-time";
import {stripeCall} from '@erpx/pos-server/public/stripe-provider';
import type { TransactionalSqlDatabase, SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { Effects } from "@erpx/pms-ui/lib/pms-engine";
import { createPmsCounterPayment, type PmsCounterPaymentUnit, type PmsCounterPaymentRepository, type Payment } from "@erpx/pms-server/application/pms-stripe";
import { holdingResources as resolveResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { requirePmsCounterPurchase, withPmsCounterPurchasedTransaction } from "@erpx/pms-server/adapters/counter-purchase-boundary";
import { requirePmsFinancialRead } from "@erpx/pms-server/adapters/property-purchase-boundary";
import { nativeStripeRefundApproveCommand } from "@erpx/pms-server/adapters/native-refund-command";
function unit(db: SqlDatabase, _whole?: TransactionalSqlDatabase, companyId = ''): PmsCounterPaymentUnit {
        const write = (kind: string, values: unknown[]): any => nativePmsOwnerWrite(companyId, kind, values);
    void _whole;
    return {
        authorize: (actor,permission)=>assertPmsProviderAuthority(db,actor,permission),
        readPmsStripePayments: (facts: {
            key: string;
        }) => nativePmsReadFirst<{
            id: string;
            request_hash: string;
        }>('pms_rd_stripe_payment_key', [facts.key], db),
        readPosConnections: facts => pmsCounterPaymentFacts(db).readPosConnections(facts),
        readPosSettings: facts => pmsCounterPaymentFacts(db).readPosSettings(facts),
        insertPmsStripePayments: (facts: {
            key: string;
            digest: string;
            propertyId: string;
            guestAccountId: string;
            companyId: string;
            account_id: string;
            livemode: boolean;
            kind: "deposit" | "receipt";
            amountMinor: number;
            fact9: string | null;
            fact10: number;
            userId: string;
            now: number;
            now2: number;
            clearing: unknown;
        }) => write('pms_w049', [facts.key, facts.digest, facts.propertyId, facts.guestAccountId, facts.companyId, facts.account_id, facts.livemode, facts.kind, facts.amountMinor, facts.fact9, facts.fact10, facts.userId, facts.now, facts.now2, facts.clearing]),
        readPmsStripePayments2: (facts: {
            id: string;
        }) => nativePmsReadFirst<Payment>('pms_rd_stripe_payment_by_id', [facts.id], db),
        updatePmsStripePayments: (facts: {
            id: string;
            qr: string;
            now: number;
            id2: string;
        }) => write('pms_w050', [facts.id, facts.qr, facts.now, facts.id2]),
        readPmsStripePayments3: (facts: {
            id: string;
            companyId: string;
        }) => nativePmsReadFirst<Payment>('pms_rd_stripe_payment_by_id_company', [facts.id, facts.companyId], db),
        updatePmsStripePayments2: (facts: {
            now: number;
            id: string;
        }) => write('pms_w051', [facts.now, facts.id]),
        updatePmsStripePayments3: (facts: {
            now: number;
            id: string;
        }) => write('pms_w052', [facts.now, facts.id]),
        updatePmsStripePayments4: (facts: {
            succeededAt: number;
            succeededAt2: number;
            id: string;
        }) => write('pms_w053', [facts.succeededAt, facts.succeededAt2, facts.id]),
        readWriteContext: () => nativePmsReadFirst('pms_rd_write_context', [], db),
        readPmsStripePayments6: (facts: {
            id: string;
        }) => nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id', [facts.id], db),
        updatePmsStripePayments5: (facts: {
            id: string;
            now: number;
            amount_minor: number;
            now2: number;
            id2: string;
        }) => write('pms_w054', [facts.id, facts.now, facts.amount_minor, facts.now2, facts.id2]),
        updatePmsProperties: (facts: {
            version: number;
            now: number;
            id: string;
        }) => write('pms_w055', [facts.version, facts.now, facts.id]),
        updatePmsStripePayments6: (facts: {
            id: string;
            now: number;
            now2: number;
            id2: string;
        }) => write('pms_w056', [facts.id, facts.now, facts.now2, facts.id2]),
        updatePmsStripePayments7: (facts: {
            now: number;
            id: string;
        }) => write('pms_w057', [facts.now, facts.id]),
        readPmsStripePayments7: (facts: {
            fact0: number;
            fact1: number;
        }) => nativePmsReadAll<{
            id: string;
        }>('pms_rd_stripe_pending', [facts.fact0, facts.fact1], db),
        updatePmsStripePayments8: (facts: {
            id: string;
        }) => write('pms_w058', [facts.id]),
        updatePmsStripePayments9: (facts: {
            fact0: string;
            id: string;
        }) => write('pms_w059', [facts.fact0, facts.id]),
        readPmsStripePayments8: () => nativePmsReadAll<{
            id: string;
        }>('pms_rd_stripe_refund_queue', [], db),
        updatePmsStripePayments11: (facts: {
            fact0: string;
            id: string;
        }) => write('pms_w060', [facts.fact0, facts.id]),
        readPmsStripePayments9: (facts: {
            paymentId: string;
            companyId: string;
        }) => nativePmsReadFirst<{ property_id: string }>('pms_rd_stripe_payment_property', [facts.paymentId, facts.companyId], db),
        readPmsStripePayments10: (facts: {
            paymentId: string;
            companyId: string;
        }) => nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_company', [facts.paymentId, facts.companyId], db),
        updatePmsStripePayments12: (facts: {
            amountMinor: number;
            fact1: string;
            userId: string;
            fact3: number;
            paymentId: string;
        }) => write('pms_w061', [facts.amountMinor, facts.fact1, facts.userId, facts.fact3, facts.paymentId]),
        insertPmsCounterRefundAttempts: (facts: {
            id: string;
            refund_generation: number;
            refundId: string;
            refund_amount_minor: number;
            fact4: string;
            fact5: string;
            fact6: string;
            now: number;
            now2: number;
        }) => write('pms_w063', [facts.id, facts.refund_generation, facts.refundId, facts.refund_amount_minor, facts.fact4, facts.fact5, facts.fact6, facts.now, facts.now2]),
        updatePmsStripePayments14: (facts: {
            refundId: string;
            now: number;
            id: string;
        }) => write('pms_w064', [facts.refundId, facts.now, facts.id]),
        updatePmsCounterRefundAttempts: (facts: {
            now: number;
            id: string;
            refund_generation: number;
        }) => write('pms_w065', [facts.now, facts.id, facts.refund_generation]),
        updatePmsStripePayments15: (facts: {
            now: number;
            id: string;
        }) => write('pms_w066', [facts.now, facts.id]),
        updatePmsStripePayments16: (facts: {
            state: "requires_action" | "processing";
            now: number;
            id: string;
        }) => write('pms_w067', [facts.state, facts.now, facts.id]),
        updatePmsCounterRefundAttempts2: (facts: {
            state: "requires_action" | "processing";
            now: number;
            id: string;
            refund_generation: number;
        }) => write('pms_w068', [facts.state, facts.now, facts.id, facts.refund_generation]),
        updatePmsCounterRefundAttempts3: (facts: {
            now: number;
            id: string;
            refund_generation: number;
        }) => write('pms_w070', [facts.now, facts.id, facts.refund_generation]),
        updatePmsStripePayments17: (facts: {
            now: number;
            id: string;
        }) => write('pms_w071', [facts.now, facts.id]),
        readPmsStripePayments15: (facts: {
            companyId: string;
        }) => nativePmsReadAll<{
            id: string;
            property_id: string;
            guest_account_id: string;
            amount_minor: number;
            refund_amount_minor: number | null;
            refund_state: string;
            last_error: string | null;
            refund_reason: string | null;
            payer_email: string | null;
        }>('pms_rd_stripe_refunds', [facts.companyId], db),
        updatePmsStripePayments18: (facts: {
            fact0: number;
            id: string;
        }) => write('pms_w072', [facts.fact0, facts.id]),
        updatePmsStripePayments19: (facts: {
            fact0: string | null;
            fact1: string;
            fact2: number;
            id: string;
        }) => write('pms_w073', [facts.fact0, facts.fact1, facts.fact2, facts.id]),
        bookingSnapshot: (arg0: string, arg1?: undefined, arg2?: true) => bookingSnapshot(db, arg0, arg1, arg2),
        snapshotMoney: (arg0: WorkContext, arg1: {
            sourceType: string;
            sourceId: string;
            amountKind: string;
            transactionDate: string;
            currency: string;
            amountUnits: string;
        }) => snapshotMoney(db, arg0, arg1),
        persistPmsRecords: (arg0: Snapshot, arg1: Map<string, string>) => persistPmsRecords(db, arg0, arg1),
        persistEffects: (arg0: WorkContext, arg1: Snapshot, arg2: Effects) => persistEffects(db, arg0, arg1, arg2),
        persist: (arg0: Snapshot, arg1: Map<string, string>) => persist(db, arg0, arg1)
    };
}
function repository(db: TransactionalSqlDatabase, companyId = ''): PmsCounterPaymentRepository { return { ...unit(db, db, companyId), requirePurchase: input => requirePmsCounterPurchase(db, input),
    transaction: (work, purchase) => purchase ? withPmsCounterPurchasedTransaction(db, purchase, tx => work(unit(tx, db, companyId))) : db.transaction(tx => work(unit(tx, db, companyId))) }; }
const application = createPmsCounterPayment({ clock: { now: () => Date.now() }, uuid: randomUUID, hash: value => createHash("sha256").update(value).digest("hex"), liveEnabled: () => process.env.PMS_STRIPE_LIVE_ENABLED, require: requirePermission, error: (status, code, message) => new ApiError(status, code, message), forActor: async (actor) => { const database=(await resolveResources(actor.holdingId)).write; await requirePmsFinancialRead(database,actor); return unit(database, undefined, actor.companyId); }, stripeCall: (...args) => stripeCall(...args), verifiedStripePaymentTime: (...args) => verifiedStripePaymentTime(...args) });
export function createPmsStripePayment(db: TransactionalSqlDatabase, actor: WorkContext, raw: unknown, key: string, now = Date.now()) { return application.createPmsStripePayment(repository(db, actor.companyId), actor, raw, key, now); }
export function pmsStripePaymentStatus(db: TransactionalSqlDatabase, actor: WorkContext, id: string, now = Date.now()) { return application.pmsStripePaymentStatus(repository(db), actor, id, now); }
export function reconcilePmsStripePayment(db: TransactionalSqlDatabase, id: string, now = Date.now()) { return application.reconcilePmsStripePayment(repository(db), id, now); }
export function drainPmsStripePayments(db: TransactionalSqlDatabase, now = Date.now()) { return application.drainPmsStripePayments(repository(db), now); }
export function requestPmsStripeRefund(db: TransactionalSqlDatabase, actor: WorkContext, paymentId: string, amountMinor: number, reason: string) { return application.requestPmsStripeRefund(repository(db, actor.companyId), actor, paymentId, amountMinor, reason); }
export function approvePmsStripeRefund(_db: TransactionalSqlDatabase, incoming: Pick<Headers, 'get'>, holdingId: string, paymentId: string) { void _db; return nativeStripeRefundApproveCommand(incoming, holdingId, paymentId); }
export function processPmsStripeRefund(db: TransactionalSqlDatabase, id: string, now = Date.now()) { return application.processPmsStripeRefund(repository(db), id, now); }
export function pmsStripeRefundsForFinance(actor: WorkContext) { return application.pmsStripeRefundsForFinance(actor); }
export function recoverPmsStripeRefund(db: TransactionalSqlDatabase, actor: WorkContext, id: string, reason: string, payerEmail?: string) { return application.recoverPmsStripeRefund(repository(db, actor.companyId), actor, id, reason, payerEmail); }
import { pmsCounterPaymentFacts } from "@erpx/pos-server/public/pms-counter-payment-facts";
import { nativePmsOwnerWrite } from "@erpx/pms-ui/public/native-pms";
import { nativePmsLockFirst, nativePmsReadAll, nativePmsReadFirst } from './native-pms-read';
