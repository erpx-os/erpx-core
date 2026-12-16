import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';

type NativeBillingEvidenceConfiguration = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
}>;

export type NativeBillingEvidenceUpload = Readonly<{
  data: Readonly<{ id: string; state: string }>;
  status: number;
}>;

export type NativeBillingEvidenceDownload = Readonly<{
  bytes: Uint8Array<ArrayBuffer>;
  contentType: string;
  contentDisposition: string;
}>;

const MAX_EVIDENCE_BYTES = 10 * 1024 * 1024;

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

const CONTEXT_HEADERS = [
  'x-erpx-context-company',
  'x-erpx-context-assignment',
  'x-erpx-context-revision',
  'x-erpx-context-assignment-version',
  'x-erpx-context-user',
  'x-erpx-context-expires-at',
  'x-erpx-platform-role',
  'x-erpx-workspace-branch',
  'x-erpx-workspace-department',
] as const;

function unavailable(): ApiError {
  return new ApiError(
    503,
    'NATIVE_BILLING_EVIDENCE_UNAVAILABLE',
    'The native Billing evidence service is unavailable.',
  );
}

function configurationInvalid(): ApiError {
  return new ApiError(
    503,
    'NATIVE_BILLING_EVIDENCE_CONFIGURATION_INVALID',
    'Billing evidence transport is misconfigured.',
  );
}

function configuration(): NativeBillingEvidenceConfiguration {
  const raw = process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG;
  if (raw === undefined) throw unavailable();
  let value: NativeBillingEvidenceConfiguration;
  try {
    value = JSON.parse(raw) as NativeBillingEvidenceConfiguration;
  } catch {
    throw configurationInvalid();
  }
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    throw configurationInvalid();
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reserved.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    value.privateBaseUrl !== base.origin ||
    !Number.isInteger(value.timeoutMs) ||
    value.timeoutMs < 250 ||
    value.timeoutMs > 30_000
  )
    throw configurationInvalid();
  return value;
}

function forwardCookieAndContext(request: Request, headers: Headers) {
  const cookie = request.headers.get('cookie');
  if (cookie) headers.set('cookie', cookie);
  for (const name of CONTEXT_HEADERS) {
    const value = request.headers.get(name);
    if (value) headers.set(name, value);
  }
}

function boundedText(value: unknown, maxBytes: number): value is string {
  return (
    typeof value === 'string' &&
    value.length > 0 &&
    new TextEncoder().encode(value).length <= maxBytes &&
    !/[\u0000-\u001f\u007f]/.test(value)
  );
}

async function errorPayload(
  response: Response,
): Promise<{ code?: string; message?: string }> {
  const text = await response.text().catch(() => '');
  if (new TextEncoder().encode(text).length > 64 * 1024) return {};
  try {
    const value = JSON.parse(text) as { error?: { code?: unknown; message?: unknown } };
    return {
      ...(boundedText(value?.error?.code, 200) ? { code: value.error.code } : {}),
      ...(boundedText(value?.error?.message, 2000)
        ? { message: value.error.message }
        : {}),
    };
  } catch {
    return {};
  }
}

async function failure(response: Response): Promise<ApiError> {
  const payload = await errorPayload(response);
  return new ApiError(
    response.status,
    payload.code ?? 'NATIVE_BILLING_EVIDENCE_FAILED',
    payload.message ?? 'The native Billing evidence request failed.',
  );
}

/**
 * Read the upload body up to one byte past the native limit. An oversized
 * body is forwarded truncated at that bound so the native owner keeps the
 * authority (and the original validation order) for the 413 decision.
 */
async function uploadBody(request: Request): Promise<Uint8Array<ArrayBuffer>> {
  const reader = request.body?.getReader();
  if (!reader) return new Uint8Array();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const chunk = await reader.read();
    if (chunk.done) break;
    total += chunk.value.byteLength;
    if (total > MAX_EVIDENCE_BYTES) {
      const room = MAX_EVIDENCE_BYTES + 1 - (total - chunk.value.byteLength);
      if (room > 0) chunks.push(chunk.value.subarray(0, room));
      await reader.cancel();
      break;
    }
    chunks.push(chunk.value);
  }
  const bytes = new Uint8Array(total > MAX_EVIDENCE_BYTES ? MAX_EVIDENCE_BYTES + 1 : total);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return bytes;
}

async function boundedBytes(
  response: Response,
  limit: number,
): Promise<Uint8Array<ArrayBuffer>> {
  if (!response.body) return new Uint8Array();
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  try {
    for (;;) {
      const chunk = await reader.read();
      if (chunk.done) break;
      total += chunk.value.byteLength;
      if (total > limit) {
        await reader.cancel();
        throw unavailable();
      }
      chunks.push(chunk.value);
    }
  } finally {
    reader.releaseLock();
  }
  const bytes = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return bytes;
}

/**
 * Forward one retained Billing evidence upload to the native owner transfer
 * router. The native router is the sole authority for origin, command key,
 * media type, size, content detection, scanner readiness, account gate and
 * quarantine retention; any missing configuration or malformed native reply
 * fails closed. The reply keeps the retained `{data:{id,state}}` shape and
 * the native 200 (settled replay) / 202 (pending) status.
 */
export async function nativeBillingEvidenceUpload(
  request: Request,
  holdingSlug: string,
): Promise<NativeBillingEvidenceUpload> {
  const config = configuration();
  const headers = new Headers({ accept: 'application/json' });
  forwardCookieAndContext(request, headers);
  const origin = request.headers.get('origin');
  if (origin) headers.set('origin', origin);
  const key = request.headers.get('idempotency-key');
  if (key) headers.set('idempotency-key', key);
  const contentType = request.headers.get('content-type');
  if (contentType) headers.set('content-type', contentType);
  const filename = request.headers.get('x-filename');
  if (filename) headers.set('x-filename', filename);
  let response: Response;
  try {
    response = await fetch(
      `${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(holdingSlug)}/billing/evidence`,
      {
        method: 'POST',
        headers,
        body: await uploadBody(request),
        cache: 'no-store',
        signal: AbortSignal.timeout(config.timeoutMs),
      },
    );
  } catch {
    throw unavailable();
  }
  if (!response.ok) throw await failure(response);
  if (response.status !== 200 && response.status !== 202) throw unavailable();
  const text = await response.text().catch(() => '');
  if (new TextEncoder().encode(text).length > 64 * 1024) throw unavailable();
  let payload: unknown;
  try {
    payload = JSON.parse(text);
  } catch {
    throw unavailable();
  }
  const data = (payload as { data?: unknown } | null)?.data;
  if (
    data === null ||
    typeof data !== 'object' ||
    Array.isArray(data) ||
    !boundedText((data as { id?: unknown }).id, 200) ||
    !boundedText((data as { state?: unknown }).state, 200)
  )
    throw unavailable();
  const row = data as { id: string; state: string };
  return { data: { id: row.id, state: row.state }, status: response.status };
}

/**
 * Forward one retained Billing evidence download to the native owner transfer
 * router. The native owner audits the access decision and returns the stored
 * bytes with their content type and attachment disposition; both headers are
 * carried back verbatim so the retained download shape is preserved exactly.
 * Any missing configuration or malformed native reply fails closed.
 */
export async function nativeBillingEvidenceDownload(
  request: Request,
  holdingSlug: string,
  evidenceId: string,
): Promise<NativeBillingEvidenceDownload> {
  const config = configuration();
  const headers = new Headers({ accept: '*/*' });
  forwardCookieAndContext(request, headers);
  let response: Response;
  try {
    response = await fetch(
      `${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(holdingSlug)}/billing/evidence/${encodeURIComponent(evidenceId)}`,
      {
        method: 'GET',
        headers,
        cache: 'no-store',
        signal: AbortSignal.timeout(config.timeoutMs),
      },
    );
  } catch {
    throw unavailable();
  }
  if (!response.ok) throw await failure(response);
  const contentType = response.headers.get('content-type');
  const contentDisposition = response.headers.get('content-disposition');
  if (!boundedText(contentType, 1024) || !boundedText(contentDisposition, 1024))
    throw unavailable();
  const bytes = await boundedBytes(response, MAX_EVIDENCE_BYTES);
  return { bytes, contentType, contentDisposition };
}
