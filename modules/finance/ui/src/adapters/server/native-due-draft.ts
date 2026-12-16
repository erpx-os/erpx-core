import 'server-only';
import {
  createNativeJournalWorkspaceClient,
  NativeFinanceReadError,
  type NativeFinanceReadConfiguration,
} from './native-journal-detail';
import { nativeFinanceCommandHttp, nativeFinanceReplyBytes } from './native-journal-post';
import { nativeFinanceConfiguration } from './native-journal-page';

const limit = 512 * 1024;
const replyLimit = 32 * 1024;
const closed = (status: number, code: string, message: string) =>
  Response.json({ error: { code, message } }, { status, headers: { 'Cache-Control': 'private, no-store' } });

function configuration(): NativeFinanceReadConfiguration | undefined {
  const raw = process.env.ERPX_NATIVE_FINANCE_DUE_DRAFT_CONFIG;
  if (raw === undefined) return undefined;
  const result = nativeFinanceConfiguration(raw);
  createNativeJournalWorkspaceClient(result);
  return result;
}

function target(settings: NativeFinanceReadConfiguration, request: Request, holdingSlug: string) {
  const host = request.headers.get('host');
  return {
    host,
    holding: settings.holdings.find(
      (held) => new URL(held.origin).host === host && held.holdingSlug === holdingSlug,
    ),
  };
}

function copiedHeaders(request: Request, host: string): Headers {
  const headers = new Headers({ host, accept: 'application/json' });
  for (const name of [
    'cookie',
    'origin',
    'content-type',
    'idempotency-key',
    'x-erpx-context-company',
    'x-erpx-context-revision',
    'x-erpx-context-assignment',
    'x-erpx-context-assignment-version',
    'x-erpx-workspace-branch',
    'x-erpx-workspace-department',
  ]) {
    const value = request.headers.get(name);
    if (value !== null) headers.set(name, value);
  }
  const cookie = headers.get('cookie');
  if (cookie && new TextEncoder().encode(cookie).length > 8192) {
    throw new NativeFinanceReadError('NATIVE_FINANCE_COOKIE_LIMIT', 413);
  }
  return headers;
}

function object(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}

function integer(value: unknown, min = 0): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= min;
}

async function reply(response: Response, max: number): Promise<unknown> {
  if (response.status >= 300 && response.status < 400) {
    void response.body?.cancel().catch(() => undefined);
    throw new NativeFinanceReadError('NATIVE_FINANCE_UNAVAILABLE', 502);
  }
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    void response.body?.cancel().catch(() => undefined);
    throw new NativeFinanceReadError(
      'NATIVE_FINANCE_RESPONSE_INVALID',
      response.status >= 400 && response.status <= 599 ? response.status : 502,
    );
  }
  const payload = await nativeFinanceReplyBytes(response.body, max);
  try {
    return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(payload));
  } catch {
    throw new NativeFinanceReadError('NATIVE_FINANCE_RESPONSE_INVALID', 502);
  }
}

function failure(value: unknown, status: number): Response {
  const error = (value as { error?: { code?: unknown; message?: unknown } })?.error;
  if (
    status < 400 ||
    status > 599 ||
    !error ||
    typeof error.code !== 'string' ||
    typeof error.message !== 'string' ||
    error.code.length > 100 ||
    error.message.length > 1000
  ) {
    return closed(502, 'NATIVE_FINANCE_UNAVAILABLE', 'Unable to confirm the Finance due draft.');
  }
  return closed(status, error.code, error.message);
}

async function command(
  request: Request,
  holdingSlug: string,
  path: string,
  validate: (value: unknown, key: string) => Record<string, unknown> | undefined,
  expectedStatus: number,
): Promise<Response> {
  const settings = configuration();
  if (!settings) return closed(503, 'NATIVE_FINANCE_UNAVAILABLE', 'Unable to confirm the Finance due draft.');
  const { host, holding } = target(settings, request, holdingSlug);
  if (!holding || !host) return closed(404, 'NOT_FOUND', 'Not found.');
  const origin = request.headers.get('origin');
  if (origin !== null && origin !== holding.origin) {
    return closed(403, 'ORIGIN_FORBIDDEN', 'Use the application origin.');
  }
  const key = request.headers.get('idempotency-key');
  if (!key || key.length < 8 || key.length > 180) {
    return closed(422, 'IDEMPOTENCY_KEY_REQUIRED', 'Idempotency-Key is required.');
  }
  let body: Uint8Array;
  try {
    body = await nativeFinanceReplyBytes(request.body, limit);
  } catch {
    return closed(413, 'BODY_TOO_LARGE', 'Use a smaller request.');
  }
  let headers: Headers;
  try {
    headers = copiedHeaders(request, host);
    headers.set('idempotency-key', key);
  } catch {
    return closed(413, 'BODY_TOO_LARGE', 'Use a smaller request.');
  }
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holdingSlug)}/finance/due-drafts${path}`, settings.privateBaseUrl);
  const controller = new AbortController();
  const cancel = () => controller.abort();
  request.signal.addEventListener('abort', cancel, { once: true });
  if (request.signal.aborted) controller.abort();
  const timer = setTimeout(cancel, settings.timeoutMs);
  try {
    const response = await nativeFinanceCommandHttp(url, headers, body, controller.signal);
    if (response.status === 404) {
      const value = await reply(response, replyLimit).catch(() => undefined);
      return value === undefined
        ? closed(404, 'NOT_FOUND', 'Not found.')
        : failure(value, 404);
    }
    const value = await reply(response, replyLimit);
    if (response.status === expectedStatus) {
      const data = validate(value, key);
      if (!data) return closed(502, 'NATIVE_FINANCE_UNAVAILABLE', 'Unable to confirm the Finance due draft.');
      return Response.json({ data }, { status: expectedStatus, headers: { 'Cache-Control': 'private, no-store' } });
    }
    return failure(value, response.status);
  } catch (error) {
    if (error instanceof NativeFinanceReadError && error.status && error.status >= 400 && error.status <= 599) {
      return closed(error.status, error.code, 'Unable to confirm the Finance due draft.');
    }
    return closed(503, 'NATIVE_FINANCE_UNAVAILABLE', 'Unable to confirm the Finance due draft.');
  } finally {
    clearTimeout(timer);
    request.signal.removeEventListener('abort', cancel);
  }
}

export async function nativeDueDraftSchedule(
  request: Request,
  holdingSlug: string,
): Promise<Response> {
  return command(
    request,
    holdingSlug,
    '',
    (value, key) => {
      const data = (value as { data?: unknown })?.data;
      if (
        !object(data) ||
        data.id !== `finance-due-${key}` ||
        data.status !== 'scheduled' ||
        data.version !== 1
      ) {
        return undefined;
      }
      return data;
    },
    201,
  );
}

export async function nativeDueDraftDecide(
  request: Request,
  holdingSlug: string,
  id: string,
  action: 'retry' | 'cancel',
): Promise<Response> {
  if (!id || id.includes('/') || id.includes('\\')) {
    return closed(404, 'NOT_FOUND', 'Finance due draft not found.');
  }
  return command(
    request,
    holdingSlug,
    `/${encodeURIComponent(id)}/${action}`,
    (value) => {
      const data = (value as { data?: unknown })?.data;
      if (
        !object(data) ||
        data.id !== id ||
        data.status !== (action === 'retry' ? 'scheduled' : 'cancelled') ||
        !integer(data.version, 2)
      ) {
        return undefined;
      }
      return data;
    },
    200,
  );
}
