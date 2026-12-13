import {hydratePmsReceiptAllocationCredits} from "./pms";
import {holdingRoutingEnabled,holdingHosts} from '@erpx/platform-contracts/holding-hosts';
import {bookingEmailDeliveryPayload} from "@erpx/pms-server/adapters/booking-email-delivery";
import "server-only";
import {publicSurfaceOrigin} from '@erpx/identity-access-server/public/public-surface-entry';
import { createHash, createHmac, randomUUID, randomBytes, createCipheriv, createDecipheriv, timingSafeEqual } from "node:crypto";
import { type BookingSearch } from "@erpx/pms-server/public/rules/pms-booking";
import { type Kind, type Property, type Snapshot } from "@erpx/pms-server/public/rules/pms";
import { effects as persistPmsEffects, persistPmsRecords } from "../public/pms";
import {stripeCall} from '@erpx/pos-server/public/stripe-provider';
import { verifiedStripePaymentTime } from "@erpx/pos-server/public/stripe-payment-time";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { holdingBindingBySlug, holdingResources, runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import { isTransactionalSqlDatabase, type SqlDatabase, type TransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import type { Effects } from "@erpx/pms-ui/lib/pms-engine";
import { createPmsBooking, type PmsBookingUnit, type PmsBookingRepository } from "@erpx/pms-server/application/pms-booking";
import { type BookingEnv, type BookingPaymentRow } from "@erpx/pms-server/domain/booking";
import { settleBookingChange, publicChangeQuote, confirmBookingChange } from "@erpx/pms-server/public/pms-booking-changes";
import { pmsBookingPublications } from "@erpx/files-server/public/pms-booking-publications";
import { pmsPropertyPurchaseAllowed, pmsPropertyPurchaseFlags, requirePmsPropertyPurchase, withPmsPropertyPurchasedTransaction } from "@erpx/pms-server/adapters/property-purchase-boundary";
import { pmsPackageEnforcementMode } from "@erpx/commercial-server/adapters/development-package-enforcement";
import { nativePmsOwnerWrite } from "@erpx/pms-ui/public/native-pms";
import { nativePmsLockFirst, nativePmsReadAll, nativePmsReadFirst } from "./native-pms-read";
export async function bookingEnv(): Promise<BookingEnv> {
    const env = await runtimeEnv();
    return {
        secret: env.BETTER_AUTH_SECRET,
        origin: publicSurfaceOrigin('booking',env.ERPX_PUBLIC_ORIGIN),
        ...(holdingRoutingEnabled(process.env)?{holdingOrigins:Object.fromEntries(holdingHosts.map(host=>[host.holdingSlug,`https://${host.hostname}`]))}:{}),
        apiKey: env.RESEND_API_KEY,
        from: env.RESEND_FROM,
    };
}
export async function bookingDatabase(slug: string) {
    const binding = await holdingBindingBySlug(slug), { write } = await holdingResources(binding.id);
    if (!isTransactionalSqlDatabase(write))
        throw new Error("POSTGRES_REQUIRED");
    return write;
}
const hash = (v: string) => createHash("sha256").update(v).digest("hex");
const sign = (secret: string, v: string) => createHmac("sha256", secret).update(`pms-booking:${v}`).digest("base64url");
function protectMail(value: string, env: BookingEnv, id: string) {
    const iv = randomBytes(12), cipher = createCipheriv("aes-256-gcm", createHash("sha256").update(`pms-mail:${env.secret}`).digest(), iv);
    cipher.setAAD(Buffer.from(id));
    const body = Buffer.concat([cipher.update(value, "utf8"), cipher.final()]);
    return JSON.stringify({
        iv: iv.toString("base64"),
        body: body.toString("base64"),
        tag: cipher.getAuthTag().toString("base64"),
    });
}
function unprotectMail(value: string, env: BookingEnv, id: string) {
    const v = JSON.parse(value), decipher = createDecipheriv("aes-256-gcm", createHash("sha256").update(`pms-mail:${env.secret}`).digest(), Buffer.from(v.iv, "base64"));
    decipher.setAAD(Buffer.from(id));
    decipher.setAuthTag(Buffer.from(v.tag, "base64"));
    return bookingEmailDeliveryPayload(Buffer.concat([
        decipher.update(Buffer.from(v.body, "base64")),
        decipher.final(),
    ]).toString("utf8"),env);
}
const same = (a: string, b: string) => {
    const x = Buffer.from(a), y = Buffer.from(b);
    return x.length === y.length && timingSafeEqual(x, y);
};
function unit(db: SqlDatabase, whole?: TransactionalSqlDatabase, companyId = ''): PmsBookingUnit<SqlStatement> {
        const write = (kind: string, values: unknown[]): any => nativePmsOwnerWrite(companyId, kind, values);
    return {
        hydrateReceiptAllocationCredits: snapshot => hydratePmsReceiptAllocationCredits(db,snapshot),
        purchaseAllowed: (propertyId, purpose) => pmsPropertyPurchaseAllowed(db, propertyId, purpose),
        purchaseFlags: propertyId => pmsPropertyPurchaseFlags(db, propertyId),
        requirePurchase: input => requirePmsPropertyPurchase(db, input),
        readPmsProperties1: (facts: {
            propertyId: string;
            lock: boolean;
        }) => facts.lock
            ? nativePmsLockFirst<{
                id: string;
                company_id: string;
                branch_id: string;
                name: string;
                business_date: string;
                state: Property["state"];
                version: number;
                config_json: string;
            }>('pms_lock_property_point', [facts.propertyId], db)
            : nativePmsReadFirst<{
                id: string;
                company_id: string;
                branch_id: string;
                name: string;
                business_date: string;
                state: Property["state"];
                version: number;
                config_json: string;
            }>('pms_rd_booking_property_point', [facts.propertyId], db),
        writePmsProperties1: (facts: {
            version: number;
            fact1: number;
            id: string;
        }) => write('pms_w025', [facts.version, facts.fact1, facts.id]),
        writePmsBookingTokens1: (facts: {
            id: `${string}-${string}-${string}-${string}-${string}`;
            propertyId: string;
            reservationId: string;
            fact3: string;
            fact4: number;
            now: number;
        }) => write('pms_w026', [facts.id, facts.propertyId, facts.reservationId, facts.fact3, facts.fact4, facts.now]),
        writePmsBookingEmails1: (facts: {
            mailId: `${string}-${string}-${string}-${string}-${string}`;
            id: string;
            reservationId: string;
            id2: `${string}-${string}-${string}-${string}-${string}`;
            slug: string;
            kind: "access" | "refund" | "change" | "cancellation" | "confirmation";
            fact6: string;
            now: number;
            now2: number;
        }) => write('pms_w027', [facts.mailId, facts.id, facts.reservationId, facts.id2, facts.slug, facts.kind, facts.fact6, facts.now, facts.now2]),
        readPmsBookingPayments1: (facts: {
            id: string;
        }) => nativePmsReadFirst<BookingPaymentRow>('pms_rd_booking_payment_by_id', [facts.id], db),
        readPmsRecords1: (facts: {
            reservation_id: string;
            property_id: string;
        }) => nativePmsReadFirst<{
            email: string;
        }>('pms_rd_booking_guest_email', [facts.reservation_id, facts.property_id], db),
        writePmsBookingPayments2: (facts: {
            id: string;
            url: string;
            fact2: number;
            id2: string;
        }) => write('pms_w031', [facts.id, facts.url, facts.fact2, facts.id2]),
        readPmsBookingReceipts2: (facts: {
            reservation_id: string;
            id: string;
        }) => nativePmsReadFirst<{
            response_json: string;
        }>('pms_rd_booking_receipt_by_attempt', [facts.reservation_id, facts.id], db),
        writePmsBookingPayments3: (facts: {
            paymentIntentId: string;
            now: number;
            id: string;
        }) => write('pms_w032', [facts.paymentIntentId, facts.now, facts.id]),
        writePmsBookingPayments4: (facts: {
            paymentIntentId: string | null;
            providerSucceededAt: number | null;
            fact2: number;
            id: string;
        }) => write('pms_w033', [facts.paymentIntentId, facts.providerSucceededAt, facts.fact2, facts.id]),
        readContext1: () => nativePmsReadFirst('pms_rd_write_context', [], db),
        readPmsBookingPayments4: (facts: {
            id: string;
        }) => nativePmsLockFirst<BookingPaymentRow>('pms_lock_booking_payment_by_id', [facts.id], db),
        writePmsBookingPayments5: (facts: {
            paymentIntentId: string | null;
            providerSucceededAt: number | null;
            fact2: number;
            id: string;
        }) => write('pms_w034', [facts.paymentIntentId, facts.providerSucceededAt, facts.fact2, facts.id]),
        writePmsBookingAllocations1: (facts: {
            fact0: `${string}-${string}-${string}-${string}-${string}`;
            id: string;
            stayId: string;
            guestAccountId: string;
            id2: string;
            amount: number;
            now: number;
        }) => write('pms_w035', [facts.fact0, facts.id, facts.stayId, facts.guestAccountId, facts.id2, facts.amount, facts.now]),
        writePmsBookingPayments6: (facts: {
            now: number;
            id: string;
        }) => write('pms_w036', [facts.now, facts.id]),
        writePmsBookingRefundRequests1: (facts: {
            fact0: `${string}-${string}-${string}-${string}-${string}`;
            id: string;
            amount_minor: number;
            now: number;
            now2: number;
        }) => write('pms_w037', [facts.fact0, facts.id, facts.amount_minor, facts.now, facts.now2]),
        writePmsBookingPayments7: (facts: {
            fact0: "expired" | "refund_review";
            fact1: "requested" | null;
            fact2: number | null;
            now: number;
            id: string;
        }) => write('pms_w038', [facts.fact0, facts.fact1, facts.fact2, facts.now, facts.id]),
        readPmsBookingTokens1: (facts: {
            fact0: string;
            now: number;
        }) => nativePmsReadFirst<{
            property_id: string;
            reservation_id: string;
        }>('pms_rd_booking_token', [facts.fact0, facts.now], db),
        readPmsBookingRefundRequests1: (facts: {
            id: string;
        }) => nativePmsReadAll<{
            id: string;
            amount_minor: number;
            state: string;
            reason: string;
        }>('pms_rd_refund_brief', [facts.id], db),
        readPmsDocuments1: (facts: {
            id: string;
            id2: string;
            id3: string;
        }) => nativePmsReadAll<{
            id: string;
            kind: string;
            created_at: number;
        }>('pms_rd_booking_documents', [facts.id, facts.id2, facts.id3], db),
        readPmsBookingPayments5: (facts: {
            id: string;
        }) => nativePmsReadFirst<{
            id: string;
            expires_at: number;
        }>('pms_rd_change_payment_pending', [facts.id], db),
        readPmsBookingLimits1: (facts: {
            fact0: string;
            bucket: number;
        }) => write('pms_w042', [facts.fact0, facts.bucket]).then((r: any) => r.row as { count: number } | null),
        readPmsProperties2: (facts: {
            propertyId: string;
            companyId: string;
            fact2: Array<string>;
            actor: WorkContext;
        }) => nativePmsReadFirst<{ id: string }>(
            facts.actor.branchId ? 'pms_rd_booking_property_scope_branch' : 'pms_rd_booking_property_scope',
            [facts.propertyId, facts.companyId, ...facts.fact2], db),
        writePmsBookingLimits1: (facts: {
            fact0: number;
        }) => write('pms_w043', [facts.fact0]),
        readPmsBookingEmails1: (facts: {
            fact0: number;
            now: number;
            now2: number;
        }) => write('pms_w044', [facts.fact0, facts.now, facts.now2]).then((r: any) => r.row as {
            id: string;
            property_id: string;
            reservation_id: string;
            token_id: string;
            holding_slug: string;
            kind: string;
            attempts: number;
            payload_json: string;
        } | null),
        writePmsBookingTokens2: (facts: {
            fact0: number;
            token_id: string;
        }) => write('pms_w045', [facts.fact0, facts.token_id]),
        writePmsBookingEmailsBlocked: facts => write('pms_w046', [facts.nextAt, facts.code, facts.id]),
        writePmsBookingEmails2: (facts: {
            now: number;
            id: string;
        }) => write('pms_w047', [facts.now, facts.id]),
        writePmsBookingEmails3: (facts: {
            fact0: "pending" | "failed";
            fact1: number;
            id: string;
        }) => write('pms_w048', [facts.fact0, facts.fact1, facts.id]),
        readPmsRecords2: (facts: {
            propertyId: string;
            fact1: Array<string>;
            search: BookingSearch | undefined;
        }) => nativePmsReadAll<{
            id: string;
            kind: Kind;
            data_json: string;
            version: number;
            updated_at: number;
        }>(facts.search ? 'pms_rd_booking_records_search' : 'pms_rd_booking_records', [facts.propertyId, ...facts.fact1], db).then(result => result.results),
        readPmsProperties3: async () => {
            const mode = await pmsPackageEnforcementMode();
            const hotels = await nativePmsReadAll<{ id: string; name: string; config_json: string }>(
                mode === "enforced" ? 'pms_rd_public_booking_hotels_enforced' : 'pms_rd_public_booking_hotels', [], db).then(result => result.results);
            if (mode === "shadow") for (const hotel of hotels) await pmsPropertyPurchaseAllowed(db, hotel.id, "new-work");
            return hotels;
        },
        readAttachmentPublications1: () => pmsBookingPublications(db, "SELECT jsonb_array_elements(config_json::jsonb->'booking'->'images')->>'publicationId' FROM pms_properties WHERE config_json::jsonb->'booking'->>'published'='true' UNION SELECT image->>'publicationId' FROM pms_properties CROSS JOIN LATERAL jsonb_array_elements(config_json::jsonb->'booking'->'roomContent') room CROSS JOIN LATERAL jsonb_array_elements(room->'images') image WHERE config_json::jsonb->'booking'->>'published'='true'").approved(),
        readPmsRecords3: (facts: {
            number: string;
            email: string;
        }) => nativePmsReadAll<{
            id: string;
            property_id: string;
        }>('pms_rd_booking_record_match', [facts.number, facts.email], db).then(result => result.results),
        persistPmsRecords: (arg0: Snapshot, arg1: Map<string, string>) => persistPmsRecords(db, arg0, arg1),
        persistPmsEffects: (arg0: WorkContext, arg1: Snapshot, arg2: Effects) => persistPmsEffects(db, arg0, arg1, arg2),
        settleBookingChange: (...args) => settleBookingChange(db, ...args),
        publicChangeQuote: (...args) => publicChangeQuote(requireWhole(whole), ...args),
        confirmBookingChange: (...args) => confirmBookingChange(requireWhole(whole), ...args)
    };
}
function repository(db: TransactionalSqlDatabase, companyId = ''): PmsBookingRepository<SqlStatement> { return { ...unit(db, db, companyId), transaction: (work, purchase) => withPmsPropertyPurchasedTransaction(db, tx => work(unit(tx, db, companyId)), purchase) }; }
function requireWhole(db: TransactionalSqlDatabase | undefined): TransactionalSqlDatabase { if (!db)
    throw new Error("A booking command requires the original transaction-capable connection"); return db; }
const application = createPmsBooking<SqlStatement>({ clock: { now: () => Date.now() }, uuid: randomUUID, hash, sign, same, protectMail, unprotectMail, bookingEnv: (...args) => bookingEnv(...args), require: requirePermission, forActor: async (actor) => unit((await holdingResources(actor.holdingId)).write, undefined, actor.companyId), error: (status, code, message) => new ApiError(status, code, message), isBusinessError: (error): error is ApiError => error instanceof ApiError, stripeCall: (...args) => stripeCall(...args), verifiedStripePaymentTime: (...args) => verifiedStripePaymentTime(...args), sendMail: fetch, timeout: () => AbortSignal.timeout(10000) });
export function bookingSnapshot(db: SqlDatabase, propertyId: string, search?: BookingSearch, lock = false) { return application.bookingSnapshot(unit(db), propertyId, search, lock); }
export function persist(db: SqlDatabase, s: Snapshot, before: Map<string, string>) { return application.persist(unit(db), s, before); }
export function queueMail(db: SqlDatabase, s: Snapshot, reservationId: string, slug: string, kind: "confirmation" | "cancellation" | "access" | "change" | "refund", env: BookingEnv, now: number) { return application.queueMail(unit(db), s, reservationId, slug, kind, env, now); }
export function bookingSummary(s: Snapshot, id: string, now: number) { return application.bookingSummary(s, id, now); }
export function bookingCheckout(db: TransactionalSqlDatabase, slug: string, id: string, env: BookingEnv, now = Date.now()) { return application.bookingCheckout(repository(db), slug, id, env, now); }
export function bookingPaymentStatus(db: TransactionalSqlDatabase, token: string, env: BookingEnv, now = Date.now()) { return application.bookingPaymentStatus(repository(db), token, env, now); }
export function authorizedBooking(db: SqlDatabase, token: string, now: number, lock = false) { return application.authorizedBooking(unit(db), token, now, lock); }
export function manageBooking(db: TransactionalSqlDatabase, token: string, now = Date.now()) { return application.manageBooking(repository(db), token, now); }
export function bookingRateLimit(db: SqlDatabase, key: string, limit = 30, now = Date.now()) { return application.bookingRateLimit(unit(db), key, limit, now); }
export function bookingError(error: unknown) { return application.bookingError(error); }
export function deliverBookingEmails(db: TransactionalSqlDatabase, env: BookingEnv, send: typeof fetch = fetch, now = Date.now()) { return application.deliverBookingEmails(repository(db), env, send, now); }
export type { BookingEnv, BookingPaymentRow };
export { bookingRefundsForFinance, processBookingRefund, requestBookingRefund } from "@erpx/pms-server/public/pms-booking-refunds";
