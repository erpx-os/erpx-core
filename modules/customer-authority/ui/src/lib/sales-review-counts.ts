import 'server-only';
import { request } from 'node:http';
import { allowedPrivateLoopbackPort } from '@erpx/platform-contracts/private-loopback';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';

export type SalesReviewCount = Readonly<{ kind: 'identity' | 'duplicates' | 'access'; count: number }>;
const reviewKinds = new Set(['identity', 'duplicates', 'access']);

const unavailable = (): never => {
  throw new ApiError(503, 'CUSTOMER_SALES_REVIEW_COUNTS_UNAVAILABLE', 'The native sales customer review counts read is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

function target(holdingSlug: string, host: string) {
  const raw = process.env.ERPX_NATIVE_CUSTOMER_AUTHORITY_READ_CONFIG;
  const endpoint = process.env.NODE_ENV === 'production' ? undefined : process.env.ERPX_DEV_NATIVE_API;
  let settings: unknown;
  try { settings = raw === undefined ? { privateBaseUrl: endpoint, timeoutMs: 5000 } : JSON.parse(raw); }
  catch { return unavailable(); }
  if (!record(settings) || typeof settings.privateBaseUrl !== 'string' || typeof settings.timeoutMs !== 'number'
    || !Number.isSafeInteger(settings.timeoutMs) || settings.timeoutMs < 250 || settings.timeoutMs > 30_000)
    return unavailable();
  if (raw !== undefined && (!Array.isArray(settings.holdings) || !settings.holdings.some(holding =>
    record(holding) && holding.holdingSlug === holdingSlug && holding.origin === `https://${host}`)))
    return unavailable();
  let base: URL;
  try { base = new URL(settings.privateBaseUrl); } catch { return unavailable(); }
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname)
    || !allowedPrivateLoopbackPort(Number(base.port), false)
    || base.username || base.password || base.pathname !== '/' || base.search || base.hash)
    return unavailable();
  return { base, timeoutMs: settings.timeoutMs };
}

const validCount = (value: unknown): value is SalesReviewCount =>
  record(value) && Object.keys(value).length === 2 &&
  typeof value.kind === 'string' && reviewKinds.has(value.kind) &&
  typeof value.count === 'number' && Number.isSafeInteger(value.count) && value.count >= 0;

function readJson(url: URL, headers: Record<string, string>, timeoutMs: number): Promise<{ status: number; body: unknown }> {
  return new Promise((resolve, reject) => {
    const upstream = request(url, { method: 'GET', headers, signal: AbortSignal.timeout(timeoutMs) }, response => {
      void (async () => {
        const chunks: Buffer[] = [];
        let bytes = 0;
        for await (const chunk of response) {
          bytes += chunk.length;
          if (bytes > 16_384) return unavailable();
          chunks.push(chunk);
        }
        resolve({ status: response.statusCode ?? 503, body: JSON.parse(Buffer.concat(chunks).toString('utf8')) });
      })().catch(reject);
    });
    upstream.once('error', reject);
    upstream.end();
  });
}

/** Forward the original signed session and this page's selected work scope. */
export async function nativeSalesCustomerReviewCounts(
  actor: WorkContext, incoming: Pick<Headers, 'get'>,
): Promise<readonly SalesReviewCount[]> {
  const host = incoming.get('host');
  const cookie = incoming.get('cookie');
  const authority = actor.authority;
  if (!host || !/^[a-z\d][a-z\d.-]{0,252}(?::\d{1,5})?$/i.test(host)
    || !cookie || Buffer.byteLength(cookie) > 8192 || !authority)
    return unavailable();
  const { base, timeoutMs } = target(actor.holdingSlug, host);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/customer-reviews/counts`, base);
  const headers: Record<string, string> = {
    host, cookie, accept: 'application/json', 'cache-control': 'no-cache',
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(authority.revision),
    'x-erpx-context-assignment-version': String(authority.assignmentVersion),
  };
  const scope = actor.scope;
  if (scope.kind !== 'holding' && scope.branchSlug) headers['x-erpx-workspace-branch'] = scope.branchSlug;
  if (scope.kind === 'department') headers['x-erpx-workspace-department'] = scope.departmentSlug;
  let result: Awaited<ReturnType<typeof readJson>>;
  try { result = await readJson(url, headers, timeoutMs); } catch { return unavailable(); }
  const { status, body } = result;
  if (status >= 400 && status < 500) {
    const error = record(body) && record(body.error) ? body.error : undefined;
    throw new ApiError(status,
      typeof error?.code === 'string' ? error.code : 'CUSTOMER_SALES_REVIEW_COUNTS_FAILED',
      typeof error?.message === 'string' ? error.message : 'The native sales customer review counts read was rejected.');
  }
  const reviews = record(body) && record(body.data) ? body.data.reviews : undefined;
  if (status !== 200 || !Array.isArray(reviews) || reviews.length !== 3 || !reviews.every(validCount)
    || new Set(reviews.map(review => review.kind)).size !== 3)
    return unavailable();
  return reviews;
}
