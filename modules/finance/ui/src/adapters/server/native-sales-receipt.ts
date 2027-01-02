import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {
  directHttp,
  NativeFinanceReadError,
  type NativeFinanceReadConfiguration,
  type NativeFinanceReadTransport,
} from './native-journal-detail';
import { nativeFinanceConfiguration, type NativeJournalPageContext } from './native-journal-page';

type Row = Record<string, string | number | null>;
export type NativeSalesReceiptSnapshot = {
  schema: 'finance.customer-receipt.v1';
  documentNumber: string;
  companyName: string;
  customerName: string;
  customerCode: string;
  date: string;
  currency: string;
  amountMinor: string;
  paymentId: string;
  paymentVersion: number;
  bankReference: string;
  journalId: string;
  allocations: { invoiceId: string; invoiceNumber: string; amountMinor: string }[];
};
export type NativeSalesReceipt = {
  sha256: string;
  receipt: Row;
  snapshot: NativeSalesReceiptSnapshot;
  status: 'issued' | 'cancelled';
};

const fail = (code: string, status?: number): never => {
  throw new NativeFinanceReadError(code, status);
};
const object = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 200): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= max;
const integer = (value: unknown, min = 0): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= min;
const sameSet = (left: readonly string[], right: unknown) => {
  if (!Array.isArray(right) || !right.every((item) => typeof item === 'string')) return false;
  const a = new Set(left);
  const b = new Set(right);
  return a.size === b.size && [...a].every((value) => b.has(value));
};

function configuration(raw: string): NativeFinanceReadConfiguration {
  const config = nativeFinanceConfiguration(raw);
  let base: URL;
  try {
    base = new URL(config.privateBaseUrl);
  } catch {
    return fail('NATIVE_FINANCE_CONFIGURATION_INVALID');
  }
  const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reserved.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    config.privateBaseUrl !== base.origin ||
    !integer(config.timeoutMs, 250) ||
    config.timeoutMs > 30000
  ) {
    return fail('NATIVE_FINANCE_CONFIGURATION_INVALID');
  }
  return config;
}

function validateSnapshot(value: unknown): value is NativeSalesReceiptSnapshot {
  if (!object(value)) return false;
  const snapshot = value as Record<string, unknown>;
  return (
    snapshot.schema === 'finance.customer-receipt.v1' &&
    text(snapshot.documentNumber) &&
    text(snapshot.companyName) &&
    text(snapshot.customerName) &&
    typeof snapshot.customerCode === 'string' &&
    typeof snapshot.date === 'string' &&
    text(snapshot.currency, 3) &&
    /^(0|[1-9][0-9]{0,15})$/.test(String(snapshot.amountMinor)) &&
    text(snapshot.paymentId) &&
    integer(snapshot.paymentVersion, 1) &&
    typeof snapshot.bankReference === 'string' &&
    text(snapshot.journalId) &&
    Array.isArray(snapshot.allocations) &&
    snapshot.allocations.every(
      (row) =>
        object(row) &&
        text(row.invoiceId) &&
        text(row.invoiceNumber) &&
        /^(0|[1-9][0-9]{0,15})$/.test(String(row.amountMinor)),
    )
  );
}

function validate(
  value: unknown,
  actor: NativeJournalPageContext,
  branchSlug: string | undefined,
  departmentSlug: string | undefined,
): NativeSalesReceipt {
  if (!object(value) || !object(value.context) || !object(value.data)) {
    return fail('NATIVE_FINANCE_SALES_RECEIPT_RESPONSE_INVALID');
  }
  const context = value.context;
  const data = value.data;
  if (
    context.userId !== actor.userId ||
    context.holdingId !== actor.holdingId ||
    context.companyId !== actor.companyId ||
    context.branchId !== actor.branchId ||
    context.departmentId !== actor.departmentId ||
    context.branchSlug !== (branchSlug ?? null) ||
    context.departmentSlug !== (departmentSlug ?? null) ||
    context.assignmentId !== actor.assignmentId ||
    context.assignmentVersion !== actor.authority?.assignmentVersion ||
    context.revision !== actor.authority?.revision ||
    !integer(context.expiresAt, 1) ||
    !sameSet(actor.modules, context.modules) ||
    !sameSet(actor.iam?.permissions ?? [], context.permissions)
  ) {
    return fail('NATIVE_FINANCE_CONTEXT_CHANGED');
  }
  if (
    !object(data.receipt) ||
    typeof data.sha256 !== 'string' ||
    !/^[a-f0-9]{64}$/.test(data.sha256) ||
    !['issued', 'cancelled'].includes(String(data.status)) ||
    !validateSnapshot(data.snapshot)
  ) {
    return fail('NATIVE_FINANCE_SALES_RECEIPT_RESPONSE_INVALID');
  }
  return {
    sha256: data.sha256,
    receipt: data.receipt as Row,
    snapshot: data.snapshot,
    status: data.status as 'issued' | 'cancelled',
  };
}

function requestHeaders(
  incoming: Pick<Headers, 'get'>,
  actor: NativeJournalPageContext,
  branchSlug: string | undefined,
  departmentSlug: string | undefined,
): Headers {
  const out = new Headers({ accept: 'application/json', 'cache-control': 'no-cache' });
  const host = incoming.get('host');
  if (host) out.set('host', host);
  const cookie = incoming.get('cookie');
  if (cookie) {
    if (new TextEncoder().encode(cookie).length > 8192) {
      return fail('NATIVE_FINANCE_COOKIE_LIMIT');
    }
    out.set('cookie', cookie);
  }
  out.set('x-erpx-context-company', actor.companyId);
  out.set('x-erpx-context-assignment', actor.assignmentId);
  out.set('x-erpx-context-revision', String(actor.authority!.revision));
  out.set('x-erpx-context-assignment-version', String(actor.authority!.assignmentVersion));
  if (branchSlug) out.set('x-erpx-workspace-branch', branchSlug);
  if (departmentSlug) out.set('x-erpx-workspace-department', departmentSlug);
  return out;
}

async function bytes(body: ReadableStream<Uint8Array> | null, max: number): Promise<Uint8Array> {
  if (!body) return new Uint8Array();
  const reader = body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  try {
    for (;;) {
      const next = await reader.read();
      if (next.done) break;
      size += next.value.length;
      if (size > max) {
        await reader.cancel();
        throw new Error('BODY_LIMIT');
      }
      chunks.push(next.value);
    }
  } finally {
    reader.releaseLock();
  }
  const result = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    result.set(chunk, offset);
    offset += chunk.length;
  }
  return result;
}

const receiptUnavailable = () => new ApiError(
  503, 'NATIVE_FINANCE_SALES_RECEIPT_UNAVAILABLE', 'Unable to load the receipt.',
);

async function receiptBusinessError(response: Response): Promise<ApiError> {
  if ([401, 403, 404, 409, 422, 503].includes(response.status)) {
    try {
      const value: unknown = JSON.parse(new TextDecoder().decode(await bytes(response.body, 8192)));
      if (object(value) && object(value.error)) {
        const { code, message } = value.error;
        if (response.status === 503) {
          if (code === 'NATIVE_FINANCE_RECEIPT_REQUIRED')
            return new ApiError(503, code, 'Use the native Field receipt interface. Native confirmation retains its issued copy.');
        } else if (text(code, 120) && /^[A-Z][A-Z0-9_]+$/.test(code) && text(message, 512)) {
          return new ApiError(response.status, code, message);
        }
      }
    } catch { /* The owner error envelope is optional. */ }
    if (response.status === 404)
      return new ApiError(404, 'RECEIPT_NOT_FOUND', 'Receipt not found in this workspace.');
  } else {
    void response.body?.cancel().catch(() => undefined);
  }
  return receiptUnavailable();
}

export function createStrictNativeSalesReceiptTransport(
  raw: string,
  transport: NativeFinanceReadTransport = directHttp,
) {
  const config = configuration(raw);
  async function request<Result>(
    incoming: Pick<Headers, 'get'>,
    actor: NativeJournalPageContext,
    holdingSlug: string,
    id: string,
    exportCopy: boolean,
    decode: (response: Response, branch?: string, department?: string) => Promise<Result>,
  ): Promise<Result> {
    const host = incoming.get('host');
    const target = config.holdings.find((holding) =>
      new URL(holding.origin).host === host && holding.holdingSlug === holdingSlug);
    if (!target || target.holdingId !== actor.holdingId)
      throw new ApiError(404, 'RECEIPT_NOT_FOUND', 'Receipt not found in this workspace.');
    if (!actor.authority || !actor.iam || actor.holdingSlug !== holdingSlug)
      throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before submitting.');
    const branch = actor.scope.kind === 'holding' ? undefined : actor.scope.branchSlug;
    const department = actor.scope.kind === 'department' ? actor.scope.departmentSlug : undefined;
    const url = new URL(
      `/api/v1/holdings/${encodeURIComponent(holdingSlug)}/finance/sales/receipts/${encodeURIComponent(id)}${exportCopy ? '/export' : ''}`,
      config.privateBaseUrl,
    );
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), config.timeoutMs);
    try {
      const outgoing = requestHeaders(incoming, actor, branch, department);
      if (exportCopy) outgoing.set('accept', 'text/html');
      const response = await transport(url, outgoing, controller.signal);
      if (response.redirected) {
        void response.body?.cancel().catch(() => undefined);
        throw receiptUnavailable();
      }
      if (response.status !== 200) throw await receiptBusinessError(response);
      return await decode(response, branch, department);
    } catch (error) {
      if (error instanceof ApiError) throw error;
      if (error instanceof NativeFinanceReadError && error.code === 'NATIVE_FINANCE_CONTEXT_CHANGED')
        throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before submitting.');
      throw receiptUnavailable();
    } finally {
      clearTimeout(timer);
    }
  }

  return {
    detail(incoming: Pick<Headers, 'get'>, actor: NativeJournalPageContext, holdingSlug: string, id: string) {
      return request(incoming, actor, holdingSlug, id, false, async (response, branch, department) => {
        if (response.headers.get('content-type')?.split(';')[0] !== 'application/json') {
          void response.body?.cancel().catch(() => undefined);
          throw receiptUnavailable();
        }
        const result = validate(await response.json(), actor, branch, department);
        if (result.receipt.id !== id || result.receipt.company_id !== actor.companyId ||
            result.receipt.payment_id !== result.snapshot.paymentId ||
            result.receipt.export_sha256 !== result.sha256 ||
            typeof result.receipt.snapshot_json !== 'string' || 'export_html' in result.receipt)
          throw receiptUnavailable();
        return result;
      });
    },
    export(incoming: Pick<Headers, 'get'>, actor: NativeJournalPageContext, holdingSlug: string, id: string) {
      return request(incoming, actor, holdingSlug, id, true, async (response) => {
        const sha256 = response.headers.get('x-document-sha256');
        if (response.headers.get('content-type')?.split(';')[0] !== 'text/html' ||
            !sha256 || !/^[a-f0-9]{64}$/.test(sha256) || !response.body) {
          void response.body?.cancel().catch(() => undefined);
          throw receiptUnavailable();
        }
        return new Response(response.body, { headers: {
          'Cache-Control': 'private, no-store',
          'Content-Type': 'text/html; charset=utf-8',
          'Content-Security-Policy': "default-src 'none'; style-src 'unsafe-inline'",
          'X-Content-Type-Options': 'nosniff',
          'X-Document-SHA256': sha256,
        } });
      });
    },
  };
}

function strictSalesReceiptTransport() {
  const raw = process.env.ERPX_NATIVE_FINANCE_SALES_RECEIPT_CONFIG
    ?? process.env.ERPX_NATIVE_FINANCE_JOURNAL_CONFIG;
  if (!raw) throw receiptUnavailable();
  try {
    return createStrictNativeSalesReceiptTransport(raw);
  } catch {
    throw receiptUnavailable();
  }
}

export async function requireNativeSalesReceipt(
  actor: NativeJournalPageContext,
  holdingSlug: string,
  id: string,
  incoming?: Pick<Headers, 'get'>,
): Promise<NativeSalesReceipt> {
  return strictSalesReceiptTransport().detail(incoming ?? (await currentSession()).requestHeaders, actor, holdingSlug, id);
}

export async function requireNativeSalesReceiptExport(
  request: Request,
  actor: NativeJournalPageContext,
  holdingSlug: string,
  id: string,
): Promise<Response> {
  return strictSalesReceiptTransport().export(request.headers, actor, holdingSlug, id);
}
