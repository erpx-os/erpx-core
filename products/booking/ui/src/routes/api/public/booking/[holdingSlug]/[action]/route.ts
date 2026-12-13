import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { z } from "zod";
import {
  bookingError,
  nativeBookingPaymentStatusCommand,
  nativeBookingRateLimitCommand,
  nativeCancelReservationCommand,
  nativeCreateReservationCommand,
  nativeGuestBookingDocumentCommand,
  nativeManageBookingCommand,
  nativePublicCatalogCommand,
  nativePublicChangeConfirmCommand,
  nativePublicChangeQuoteCommand,
  nativePublicOffersCommand,
  nativePublicQuoteCommand,
  nativeRecoverBookingCommand,
} from "@erpx/pms-server/public/pms-booking";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { readBoundedPublicBookingBody } from "@erpx/pms-server/public/public-booking-body";
export const dynamic = "force-dynamic";
// Surface partition (migrate.surface.booking): both GET reads are
// rate-limited per IP (60/min); presented payment-attempt
// and Bearer tokens are bounded at the native 200-char cap before crossover.
// The poll requires exactly one non-empty attempt, like the SSR payment-return
// page (missing/repeated values are rejected before any DB or owner call).
// Every guest booking action below dispatches to the native Rust
// producers through the native-public-booking-command client: catalog,
// availability (offers), quote, reservations (create plus the GET
// payment-status poll), change-quote/cancel-quote,
// change-confirm/cancel-confirm, the whole-booking cancel composite,
// booking manage, the guest document read, and booking recovery. There
// is no retained-TypeScript fallback in this route: missing native
// configuration fails closed with a typed 503.
// PMS_STRIPE_BOOKING_ENABLED=false keeps the pilot kill-switch.
const NATIVE_CHANGE_ACTIONS = new Set([
  "cancel",
  "change-quote",
  "change-confirm",
  "cancel-quote",
  "cancel-confirm",
]);
const POST_ACTIONS = new Set([
  "availability",
  "quote",
  "reservations",
  ...NATIVE_CHANGE_ACTIONS,
  "manage",
  "recover",
  "document",
]);
// Mutations under the strict per-IP rate limit (5/min vs 60/min reads).
const STRICT_ACTIONS = new Set([
  "reservations",
  "recover",
  "cancel",
  "change-confirm",
  "cancel-confirm",
]);
// Token-bearing URLs (payment attempt, bearer flows) must not leak via
// Referrer, be stored by shared caches, or be sniffed as non-JSON — on
// success and error responses alike.
const HEADERS = {
  "Cache-Control": "private, no-store",
  "Referrer-Policy": "no-referrer",
  "X-Content-Type-Options": "nosniff",
};
function failure(error: unknown) {
  const response = errorResponse(bookingError(error));
  for (const [key, value] of Object.entries(HEADERS)) response.headers.set(key, value);
  return response;
}
// Only the Cloudflare edge address may key a rate-limit bucket; a
// client-supplied X-Forwarded-For chain is spoofable and must not rotate
// buckets (mirrors the marketing public surface). Absent (local dev)
// keeps the historical 'local' bucket; a malformed value fails closed.
function clientIp(request: Request) {
  const ip = request.headers.get("cf-connecting-ip")?.trim() || "local";
  if (ip.length > 200 || /[\s,\u0000-\u001f\u007f]/.test(ip))
    throw new ApiError(422, "BOOKING_CLIENT_INVALID", "Use the booking website");
  return ip;
}
type Context = { params: Promise<{ holdingSlug: string; action: string }> };
export async function GET(request: Request, { params }: Context) {
  try {
    if (process.env.PMS_STRIPE_BOOKING_ENABLED === 'false')
      throw new ApiError(404, "BOOKING_COMING_SOON", "Online booking is not available in the pilot");
    const { holdingSlug, action } = await params;
    if(action==='reservations'){const attempts=new URL(request.url).searchParams.getAll('attempt');const attempt=attempts.length===1?attempts[0]:"";if(!attempt||attempt.length>200||/[\s\u0000-\u001f\u007f]/.test(attempt))throw new ApiError(422,"BOOKING_ATTEMPT_INVALID","Invalid booking payment link");await nativeBookingRateLimitCommand(request.headers,holdingSlug,`public:reservations-poll:${clientIp(request)}`,60);return Response.json(canonicalDestinationLinks({data:await nativeBookingPaymentStatusCommand(request.headers,holdingSlug,attempt)}),{headers:HEADERS});}
    if (action !== "catalog")
      throw new ApiError(404, "NOT_FOUND", "Page not found");
    await nativeBookingRateLimitCommand(request.headers, holdingSlug, `public:catalog:${clientIp(request)}`, 60);
    return Response.json(
      canonicalDestinationLinks({ data: await nativePublicCatalogCommand(request.headers, holdingSlug) }),
      { headers: HEADERS },
    );
  } catch (e) {
    return failure(e);
  }
}
export async function POST(request: Request, { params }: Context) {
  try {
    if (process.env.PMS_STRIPE_BOOKING_ENABLED === 'false')
      throw new ApiError(404, "BOOKING_COMING_SOON", "Online booking is not available in the pilot");
    if (request.headers.get("origin") !== requestPublicOrigin(request))
      throw new ApiError(403, "ORIGIN_FORBIDDEN", "Use the booking website");
    const { holdingSlug, action } = await params;
    if (!POST_ACTIONS.has(action))
      throw new ApiError(404, "NOT_FOUND", "Page not found");
    if (request.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase() !== "application/json")
      throw new ApiError(415, "CONTENT_TYPE_UNSUPPORTED", "Use booking JSON.");
    const text = await readBoundedPublicBookingBody(request);
    let body: unknown;
    try {
      body = JSON.parse(text);
    } catch {
      throw new ApiError(422, "INVALID_JSON", "Invalid request");
    }
    const ip = clientIp(request);
    await nativeBookingRateLimitCommand(
      request.headers,
      holdingSlug,
      `public:${action}:${ip}`,
      STRICT_ACTIONS.has(action) ? 5 : 60,
    );
    await nativeBookingRateLimitCommand(
      request.headers,
      holdingSlug,
      `global:${action}`,
      action === "recover" ? 100 : 1000,
    );
    // RFC 6750 scheme is case-insensitive; anything else stays an empty
    // token and is rejected by the owner port. The owner port caps presented
    // tokens at 200 chars (native MAX_TOKEN_LEN, authorizedBooking), so an
    // oversized value collapses to that same empty-token rejection instead
    // of reaching hashing/storage unbounded. Issued tokens are
    // `uuid.signature` with no whitespace, so an interior-whitespace/control
    // value collapses the same way. (proposalToken is exempt: it is a signed
    // payload and stays bounded by its zod schema below.)
    const presented = /^Bearer\s+(.+)$/i.exec(request.headers.get("authorization") ?? "")?.[1].trim() ?? "";
    const token = presented.length > 200 || /[\s\u0000-\u001f\u007f]/.test(presented) ? "" : presented;
    let data: unknown;
    if (action === "availability") {
      const v = z
        .object({
          search: z.unknown(),
          propertyId: z.string().max(128).optional(),
        })
        .parse(body);
      data = await nativePublicOffersCommand(request.headers, holdingSlug, v.search, v.propertyId);
    } else if (action === "quote") {
      const v = z
        .object({ propertyId: z.string().min(1).max(128), rooms: z.unknown() })
        .parse(body);
      data = await nativePublicQuoteCommand(request.headers, holdingSlug, v.propertyId, v.rooms);
    } else if (action === "reservations")
      data = await nativeCreateReservationCommand(
        request.headers,
        holdingSlug,
        body,
        request.headers.get("Idempotency-Key") ?? "",
      );
    else if (action === "manage") data = await nativeManageBookingCommand(request.headers, holdingSlug, token);
    else if(action === "document")data=await nativeGuestBookingDocumentCommand(request.headers,holdingSlug,token,body);
    else if (action === "change-quote" || action === "cancel-quote") data = await nativePublicChangeQuoteCommand(request.headers, holdingSlug, token, action === "change-quote" ? "change" : "cancel", body);
    else if (action === "change-confirm" || action === "cancel-confirm") {
      const v = z.object({proposalToken:z.string().min(1).max(100000)}).parse(body);
      data = await nativePublicChangeConfirmCommand(request.headers, holdingSlug, token, v.proposalToken, request.headers.get("Idempotency-Key") ?? "", action.startsWith("cancel")?"cancel":"change");
    }
    else if (action === "cancel")
      data = await nativeCancelReservationCommand(request.headers, holdingSlug, token);
    else if (action === "recover")
      data = await nativeRecoverBookingCommand(request.headers, holdingSlug, body);
    else throw new ApiError(404, "NOT_FOUND", "Page not found");
    return Response.json(
      canonicalDestinationLinks({ data }),
      { headers: HEADERS },
    );
  } catch (e) {
    return failure(e);
  }
}
