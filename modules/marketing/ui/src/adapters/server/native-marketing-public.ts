import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';

/**
 * Strict server-side client for the native anonymous Marketing public-form
 * submission route. Anonymous by contract: no WorkContext, session cookie or
 * context headers are ever forwarded; the registered Holding target is
 * resolved by Holding slug (or Company, for direct callers) from private
 * configuration and the owner route re-derives tenant, version, consent,
 * presentation, rate-limit and receipt rules inside its own transaction.
 * No TypeScript SQL and no fallback: a missing transport or invalid reply
 * fails closed.
 *
 * Route contract (mounted by composition in the native owner):
 *   POST /api/v1/holdings/{holdingSlug}/marketing/public-forms/{formId}/submissions
 *   headers: host/origin of the registered Holding, content-type
 *     application/json, idempotency-key, x-erpx-public-ip
 *   body: { versioned, contactName, contactDetail, brief, consentAccepted:
 *     true, source, campaignId?, formVersion? }
 *   201 { data: { id, status: 'pending' } }
 *   errors: { error: { code, message } } with the owner status preserved
 *     (404 FORM_NOT_FOUND, 409 FORM_CHANGED/IDEMPOTENCY_CONFLICT, 422
 *     FORM_VERSION_REQUIRED, 429 FORM_RATE_LIMIT, ...).
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ base: string; timeoutMs: number; holdings: readonly Holding[] }>;

export type NativeMarketingPublicReceipt = Readonly<{ id: string; status: 'pending' }>;
export type NativeMarketingPublicSubmissionInput = Readonly<{
  /** Exactly one selector: the URL Holding slug (route) or the Company. */
  companyId?: string;
  holdingSlug?: string;
  formId: string;
  versioned: boolean;
  key: string;
  ip: string;
  body: Readonly<{
    contactName: string;
    contactDetail: string;
    brief: string;
    consentAccepted: true;
    source: string;
    campaignId?: string;
    formVersion?: number;
  }>;
}>;
export type NativeMarketingPublicFetch = (url: URL, init: RequestInit) => Promise<Response>;

const unavailable = (): never => {
  throw new ApiError(503, 'MARKETING_PUBLIC_NATIVE_UNAVAILABLE', 'The native Marketing public submission service is unavailable.');
};
const invalidConfig = (): never => {
  throw new ApiError(503, 'MARKETING_PUBLIC_NATIVE_CONFIG_INVALID', 'The native Marketing public submission transport is misconfigured.');
};
const invalidInput = (): never => {
  throw new ApiError(422, 'MARKETING_PUBLIC_REQUEST_INVALID', 'Use one bounded public form submission.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const validId = (v: unknown): v is string =>
  typeof v === 'string' && v.length >= 1 && v.length <= 200 && /^[A-Za-z0-9_.:-]+$/.test(v);
const validSlug = (v: unknown): v is string => typeof v === 'string' && /^[a-z0-9_-]{1,128}$/.test(v);
const text = (v: unknown, min: number, max: number): v is string =>
  typeof v === 'string' && v.length >= min && v.length <= max && !/[\u0000-\u001f\u007f]/.test(v);

/** Selector presence only; an absent configuration never probes the service. */
export function nativeMarketingPublicConfigured(): boolean {
  return process.env.ERPX_NATIVE_MARKETING_PUBLIC_CONFIG !== undefined;
}

function configuration(raw: string | undefined): Settings {
  if (raw === undefined) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return invalidConfig(); }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings)) return invalidConfig();
  if (typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return invalidConfig();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return invalidConfig(); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  ) return invalidConfig();
  const holdings = value.holdings.map((item: unknown): Holding => {
    if (!record(item) || typeof item.origin !== 'string' || !validSlug(item.holdingSlug) || !validId(item.holdingId) || !validId(item.companyId)) return invalidConfig();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return invalidConfig(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password) return invalidConfig();
    return { origin: item.origin, holdingSlug: item.holdingSlug as string, holdingId: item.holdingId as string, companyId: item.companyId as string };
  });
  if (holdings.length < 1 || holdings.length > 64) return invalidConfig();
  if (new Set(holdings.map((h) => h.companyId)).size !== holdings.length) return invalidConfig();
  if (new Set(holdings.map((h) => h.holdingSlug)).size !== holdings.length) return invalidConfig();
  return { base: base.origin, timeoutMs: value.timeoutMs, holdings };
}

function receipt(payload: unknown): NativeMarketingPublicReceipt {
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  if (!data || Object.keys(data).length !== 2 || !validId(data.id) || data.status !== 'pending') return unavailable();
  return { id: data.id, status: 'pending' };
}

export function createNativeMarketingPublicClient(raw: string | undefined, fetchImpl: NativeMarketingPublicFetch = fetch) {
  const config = configuration(raw);
  return {
    async submit(input: NativeMarketingPublicSubmissionInput): Promise<NativeMarketingPublicReceipt> {
      const { companyId, holdingSlug, formId, versioned, key, ip, body } = input;
      const selectorValid =
        (companyId !== undefined && holdingSlug === undefined && validId(companyId)) ||
        (holdingSlug !== undefined && companyId === undefined && validSlug(holdingSlug));
      if (
        !selectorValid || !validId(formId) || typeof versioned !== 'boolean' ||
        !/^[A-Za-z0-9:_.-]{8,180}$/.test(key) ||
        !text(ip, 1, 200) || /[\s,]/.test(ip) ||
        !record(body) || body.consentAccepted !== true ||
        !text(body.contactName, 2, 160) || !text(body.contactDetail, 3, 2000) ||
        !text(body.brief, 3, 3000) || !text(body.source, 2, 120) ||
        (body.campaignId !== undefined && !text(body.campaignId, 1, 200)) ||
        (body.formVersion !== undefined && (!Number.isSafeInteger(body.formVersion) || body.formVersion < 1))
      ) return invalidInput();
      const matches = config.holdings.filter((holding) =>
        holdingSlug !== undefined ? holding.holdingSlug === holdingSlug : holding.companyId === companyId,
      );
      if (matches.length !== 1) return unavailable();
      const target = matches[0]!;
      const url = new URL(
        `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/marketing/public-forms/${encodeURIComponent(formId)}/submissions`,
        config.base,
      );
      const headers = new Headers({
        host: new URL(target.origin).host,
        origin: target.origin,
        accept: 'application/json',
        'cache-control': 'no-cache',
        'content-type': 'application/json',
        'idempotency-key': key,
        'x-erpx-public-ip': ip,
      });
      let response: Response;
      try {
        response = await fetchImpl(url, {
          method: 'POST',
          headers,
          body: JSON.stringify({
            versioned,
            contactName: body.contactName,
            contactDetail: body.contactDetail,
            brief: body.brief,
            consentAccepted: true,
            source: body.source,
            ...(body.campaignId !== undefined ? { campaignId: body.campaignId } : {}),
            ...(body.formVersion !== undefined ? { formVersion: body.formVersion } : {}),
          }),
          cache: 'no-store',
          redirect: 'error',
          signal: AbortSignal.timeout(config.timeoutMs),
        });
      } catch { return unavailable(); }
      if (response.status !== 200 && response.status !== 201) {
        const payload: unknown = await response.json().catch((): unknown => null);
        void response.body?.cancel().catch(() => undefined);
        const err = record(payload) && record(payload.error) ? payload.error : undefined;
        if (response.status >= 400 && response.status < 500 && typeof err?.code === 'string' && err.code.length > 0) {
          throw new ApiError(
            response.status,
            err.code,
            typeof err.message === 'string' && err.message.length > 0 ? err.message : 'The native Marketing public submission was rejected.',
          );
        }
        return unavailable();
      }
      if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') return unavailable();
      const payload: unknown = await response.json().catch((): unknown => null);
      return receipt(payload);
    },
  };
}

/** Submit one anonymous public form through the native owner route; fails closed when unconfigured. */
export async function submitNativeMarketingPublicSubmission(
  input: NativeMarketingPublicSubmissionInput,
): Promise<NativeMarketingPublicReceipt> {
  const raw = process.env.ERPX_NATIVE_MARKETING_PUBLIC_CONFIG;
  return createNativeMarketingPublicClient(raw).submit(input);
}
