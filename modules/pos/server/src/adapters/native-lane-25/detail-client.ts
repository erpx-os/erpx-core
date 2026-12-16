import "server-only";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativePosEvidenceConfiguration } from "./client";

/**
 * Strict private transport for the native POS evidence detail rows (wave 2).
 * The axum owner executes the byte-identical retired SQL with sqlx, owns the
 * projection and enforces Company scope. This bridge carries no SQL and has no
 * fallback reader; every failure fails closed with ApiError(503).
 *
 * The target is selected only from the caller's current WorkContext holding
 * identity. Every registered Holding has its own config entry; an unknown pair
 * fails closed with 409 and there is no first-Holding default.
 */
type DetailActor = Readonly<{
  holdingId: string;
  holdingSlug: string;
  companyId: string;
  branchId?: string | null;
}>;
type DetailFilters = Readonly<{
  kind: "refund" | "payment";
  id: string;
  from: string;
  to: string;
  currency: string;
}>;
type NativePosEvidenceDetailRow = Readonly<Record<string, string | null>>;

const ENV = "ERPX_NATIVE_POS_LANE25_CONFIG";
const KINDS = new Set(["refund", "payment"]);
const REFUND_KEYS = [
  "source_id", "sale_id", "source_type", "receipt_number", "business_date",
  "accounting_date", "currency", "state", "amount_minor", "contribution_minor",
  "refunded_minor", "revision", "sale_version", "branch_id",
];
const PAYMENT_KEYS = [
  "source_id", "source_type", "sale_id", "receipt_number", "business_date",
  "accounting_date", "currency", "sale_state", "state", "method", "amount_minor",
  "refunded_minor", "contribution_minor", "revision", "sale_version", "branch_id",
  "created_at",
];

const unavailable = (code = "NATIVE_POS_LANE25_DETAIL_UNAVAILABLE", status = 503): never => {
  throw new ApiError(status, code, "The native POS evidence detail service is unavailable.");
};
const object = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);
const id = (value: unknown, max = 240): value is string =>
  typeof value === "string" && value.length > 0 && value.length <= max
  && /^[A-Za-z0-9._:-]+$/.test(value);
const date = (value: unknown): value is string =>
  typeof value === "string" && /^\d{4}-\d{2}-\d{2}$/.test(value);

function validRow(kind: string, value: unknown): value is NativePosEvidenceDetailRow {
  if (!object(value)) return false;
  const keys = kind === "refund" ? REFUND_KEYS : PAYMENT_KEYS;
  const names = Object.keys(value);
  if (names.length !== keys.length || !keys.every((key) => names.includes(key))) return false;
  if (value.source_type !== kind || !id(value.source_id) || !id(value.sale_id)) return false;
  if (!date(value.business_date) || !/^[A-Z]{3}$/.test(String(value.currency))) return false;
  return keys.every((key) => {
    const cell = value[key];
    return cell === null || typeof cell === "string";
  }) && typeof value.amount_minor === "string" && value.amount_minor.length > 0;
}

/** Request one bounded, Company-scoped evidence detail row from the native owner. */
export async function nativePosEvidenceDetail(
  actor: DetailActor,
  filters: DetailFilters,
): Promise<NativePosEvidenceDetailRow | null> {
  const config = nativePosEvidenceConfiguration(process.env[ENV]);
  if (
    !id(actor.holdingId) || !id(actor.holdingSlug, 128) || !id(actor.companyId)
    || (actor.branchId !== undefined && actor.branchId !== null && !id(actor.branchId))
    || !KINDS.has(filters.kind) || !id(filters.id)
    || !date(filters.from) || !date(filters.to) || filters.from > filters.to
    || !/^[A-Z]{3}$/.test(filters.currency)
  )
    return unavailable("NATIVE_POS_LANE25_DETAIL_REQUEST_INVALID", 422);

  const target = config.holdings.find(
    (holding) => holding.holdingId === actor.holdingId && holding.holdingSlug === actor.holdingSlug,
  );
  if (!target) return unavailable("WORK_CONTEXT_CHANGED", 409);

  const headers = new Headers({
    host: target.host,
    origin: target.origin,
    accept: "application/json",
    "content-type": "application/json",
    "cache-control": "no-cache",
    "x-erpx-context-company": actor.companyId,
  });
  if (actor.branchId) headers.set("x-erpx-workspace-branch", actor.branchId);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/pos/evidence/detail`,
    config.base,
  );
  let response: Response;
  try {
    response = await fetch(url, {
      method: "POST",
      headers: Object.fromEntries(headers),
      body: JSON.stringify({
        kind: filters.kind,
        id: filters.id,
        from: filters.from,
        to: filters.to,
        currency: filters.currency,
      }),
      cache: "no-store",
      redirect: "error",
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    const payload = await response.json().catch((): unknown => null);
    const error = object(payload) && object(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500)
      throw new ApiError(
        response.status,
        typeof error?.code === "string" && error.code.length <= 100 ? error.code : "NATIVE_POS_LANE25_DETAIL_READ_FAILED",
        typeof error?.message === "string" && error.message.length <= 300 ? error.message : "The native POS evidence detail read was rejected.",
      );
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const row = object(payload) ? payload.row : undefined;
  if (row !== null && !validRow(filters.kind, row))
    return unavailable("NATIVE_POS_LANE25_DETAIL_RESPONSE_INVALID");
  return row as NativePosEvidenceDetailRow | null;
}
