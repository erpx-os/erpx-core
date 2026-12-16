import 'server-only';

/** Shared strict transport plumbing for the native Customer 360 HTTP bridges
 * (notes + executive activity + read-plan). Each bridge keeps its own error class/codes;
 * only the byte-identical config parsing, host resolution and bounded JSON
 * read live here. No caller-supplied SQL, URL or authority is accepted. */

export type NativeTransportConfiguration = Readonly<{
  privateBaseUrl: string;
  holdings: readonly Readonly<{ origin: string; holdingSlug: string; holdingId: string }>[];
  timeoutMs: number;
}>;

type NativeTransportFail = (code: string, status?: number) => never;

export const isObject = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
export const isText = (value: unknown, maximum = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= maximum;
export const isInteger = (value: unknown, minimum = 0): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= minimum;

export function nativeTransportConfiguration(
  raw: string,
  fail: NativeTransportFail,
  invalidCode: string,
): NativeTransportConfiguration {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return fail(invalidCode);
  }
  if (
    !isObject(value) ||
    !isText(value.privateBaseUrl) ||
    !isInteger(value.timeoutMs, 250) ||
    value.timeoutMs > 30000 ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  )
    return fail(invalidCode);
  const base = new URL(value.privateBaseUrl);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    [3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080].includes(
      Number(base.port),
    ) ||
    (Number(base.port) >= 3200 && Number(base.port) <= 3299) ||
    value.privateBaseUrl !== base.origin
  )
    return fail(invalidCode);
  const holdings = new Set<string>();
  for (const holding of value.holdings) {
    if (
      !isObject(holding) ||
      !isText(holding.origin) ||
      !isText(holding.holdingId) ||
      !isText(holding.holdingSlug, 128) ||
      !/^[a-z0-9_-]+$/.test(holding.holdingSlug)
    )
      return fail(invalidCode);
    const origin = new URL(holding.origin);
    if (
      origin.protocol !== 'https:' ||
      holding.origin !== origin.origin ||
      holdings.has(origin.host)
    )
      return fail(invalidCode);
    holdings.add(origin.host);
  }
  return {
    privateBaseUrl: value.privateBaseUrl,
    holdings: value.holdings as NativeTransportConfiguration['holdings'],
    timeoutMs: value.timeoutMs,
  };
}

/** Forwarded host wins when non-empty; otherwise the direct host header. */
export function incomingHost(incoming: Pick<Headers, 'get'>): string | null | undefined {
  const forwarded = incoming.get('x-forwarded-host')?.split(',')[0]?.trim();
  return forwarded && forwarded.length > 0 ? forwarded : incoming.get('host');
}

export async function boundedNativeJson(
  response: Response,
  limit: number,
  fail: NativeTransportFail,
  invalidCode: string,
  limitCode: string,
): Promise<unknown> {
  if (
    response.headers.get('content-type')?.split(';')[0]?.trim() !==
      'application/json' ||
    !response.body
  ) {
    void response.body?.cancel().catch(() => undefined);
    return fail(invalidCode);
  }
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > limit) {
      await reader.cancel();
      return fail(limitCode);
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  try {
    return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
  } catch {
    return fail(invalidCode);
  }
}
