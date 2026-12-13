import "server-only";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { bookingDatabase } from "@erpx/pms-server/public/pms-booking";
import { nativeBookingPaymentStatusCommand } from "@erpx/pms-server/adapters/native-public-booking-command";

/** The fields the SSR booking page consumes from the payment poll. Extra
 * native fields pass through; missing or mistyped consumed fields fail
 * closed like the native client instead of rendering a partial return. */
export type BookingPaymentPresentationStatus = {
  readonly number: string;
  readonly state: "cancelled" | "confirmed" | "expired" | "payment_pending" | "refund_review";
  readonly paymentState: "received" | "pay_at_hotel";
  readonly checkoutUrl: string | null;
  readonly managementToken: string | undefined;
  readonly refundState: string | null;
  readonly hotel: Readonly<{ readonly id: string }>;
  readonly [key: string]: unknown;
};

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);
const invalid = (): never => {
  throw new ApiError(503, "NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID", "The native public booking service is unavailable.");
};

/** The SSR poll is anonymous (the attempt token is the credential); the
 * native client only forwards an optional cookie, so none is sent. */
const noCookieHeaders: Pick<Headers, "get"> = { get: () => null };

function toPresentationStatus(data: Readonly<Record<string, unknown>>): BookingPaymentPresentationStatus {
  const hotel = record(data.hotel) ? data.hotel : undefined;
  if (!hotel || typeof hotel.id !== "string" || hotel.id.length === 0) return invalid();
  if (typeof data.number !== "string" || data.number.length === 0) return invalid();
  if (data.state !== "cancelled" && data.state !== "confirmed" && data.state !== "expired" && data.state !== "payment_pending" && data.state !== "refund_review") return invalid();
  if (data.paymentState !== "received" && data.paymentState !== "pay_at_hotel") return invalid();
  if (!(typeof data.checkoutUrl === "string" || data.checkoutUrl === null || data.checkoutUrl === undefined)) return invalid();
  if (!(typeof data.refundState === "string" || data.refundState === null || data.refundState === undefined)) return invalid();
  if (!(typeof data.managementToken === "string" || data.managementToken === null || data.managementToken === undefined)) return invalid();
  return {
    ...data,
    hotel: { ...hotel, id: hotel.id },
    number: data.number,
    state: data.state,
    paymentState: data.paymentState,
    checkoutUrl: typeof data.checkoutUrl === "string" ? data.checkoutUrl : null,
    managementToken: typeof data.managementToken === "string" ? data.managementToken : undefined,
    refundState: typeof data.refundState === "string" ? data.refundState : null,
  };
}

/** Native-only payment poll behind the unchanged page shape. Holding
 * resolution stays eager, so an unknown slug still surfaces
 * HOLDING_NOT_FOUND for the page's notFound handling; the read itself
 * runs in the native owner and missing configuration fails closed there
 * (503), with no TypeScript settlement fallback. */
export async function bookingPaymentPresentationQueries(holdingSlug: string) {
  await bookingDatabase(holdingSlug);
  return {
    bookingPaymentStatus: async (attempt: string): Promise<BookingPaymentPresentationStatus> =>
      toPresentationStatus(await nativeBookingPaymentStatusCommand(noCookieHeaders, holdingSlug, attempt)),
  };
}
