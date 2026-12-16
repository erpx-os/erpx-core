import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { DocumentPageInput } from '@erpx/files-server/domain/document-derivatives';

/**
 * Strict private transport for the ONE native document-page derivative route
 * (`POST /api/v1/holdings/{slug}/attachments/{id}/derivatives`).
 *
 * The axum owner opens its own serializable unit, resolves the owning expense
 * authority and writes the Files-owned derivative rows and bytes. This bridge
 * carries the raw JPEG body and typed actor facts only, never SQL, and fails
 * closed with no TypeScript fallback: a missing or malformed
 * `ERPX_NATIVE_FILES_CONFIG`, an unregistered Holding or a malformed reply is
 * a 503, never a default Holding and never the retired TS service path.
 */
export type NativeDocumentDerivativeActor = Pick<
  WorkContext,
  'userId' | 'assignmentId' | 'companyId' | 'branchId' | 'departmentId' | 'holdingId' | 'holdingSlug'
>;
export type NativeDocumentDerivativeInput = DocumentPageInput;
export type NativeDocumentDerivativeTransport = (
  url: URL,
  headers: Record<string, string>,
  body: Buffer,
  timeoutMs: number,
) => Promise<{ status: number; value: unknown }>;
export type NativeDocumentDerivativeOptions = Readonly<{
  cookie?: string | null;
  transport?: NativeDocumentDerivativeTransport;
}>;

type Holding = Readonly<{
  origin: string;
  host: string;
  holdingId: string;
  holdingSlug: string;
  companyId: string;
}>;
type Settings = Readonly<{ base: string; timeoutMs: number; holdings: readonly Holding[] }>;

const ENV = 'ERPX_NATIVE_FILES_CONFIG';
const RESERVED = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const MAX_PAGE_BYTES = 2 * 1024 * 1024;

const unavailable = (
  code = 'NATIVE_DOCUMENT_DERIVATIVE_UNAVAILABLE',
  message = 'The native Files document derivative service is unavailable.',
): never => {
  throw new ApiError(503, code, message);
};
const object = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 512): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown, max = 200): value is string =>
  text(value, max) && !/[\u0000-\u001f/?#\\]/.test(value);
const exactKeys = (value: Record<string, unknown>, keys: readonly string[]): boolean =>
  Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));

/** Parse and validate 1..64 distinct registered Holdings from `ERPX_NATIVE_FILES_CONFIG`. */
export function parseNativeDocumentDerivativeConfig(value: unknown): Settings {
  if (
    !object(value) ||
    !text(value.privateBaseUrl) ||
    typeof value.timeoutMs !== 'number' ||
    !Number.isSafeInteger(value.timeoutMs) ||
    value.timeoutMs < 250 ||
    value.timeoutMs > 30_000 ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  )
    return unavailable('NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_INVALID');
  let base: URL;
  try {
    base = new URL(String(value.privateBaseUrl));
  } catch {
    return unavailable('NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_INVALID');
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    RESERVED.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    base.origin !== value.privateBaseUrl
  )
    return unavailable('NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_INVALID');

  const holdings: Holding[] = [];
  const ids = new Set<string>();
  const targets = new Set<string>();
  for (const item of value.holdings) {
    if (
      !object(item) ||
      !text(item.origin) ||
      !identifier(item.holdingId) ||
      !identifier(item.companyId) ||
      !text(item.holdingSlug, 128) ||
      !/^[a-z0-9_-]+$/.test(item.holdingSlug)
    )
      return unavailable('NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_INVALID');
    let origin: URL;
    try {
      origin = new URL(String(item.origin));
    } catch {
      return unavailable('NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_INVALID');
    }
    if (
      origin.protocol !== 'https:' ||
      origin.origin !== item.origin ||
      origin.port ||
      origin.username ||
      origin.password ||
      ids.has(String(item.holdingId)) ||
      targets.has(`${origin.host}\u0000${String(item.holdingSlug)}`)
    )
      return unavailable('NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_INVALID');
    ids.add(String(item.holdingId));
    targets.add(`${origin.host}\u0000${String(item.holdingSlug)}`);
    holdings.push({
      origin: origin.origin,
      host: origin.host,
      holdingId: String(item.holdingId),
      holdingSlug: String(item.holdingSlug),
      companyId: String(item.companyId),
    });
  }
  return { base: base.origin, timeoutMs: value.timeoutMs, holdings };
}

/** Pick exactly one registered Holding by Holding identity; no first-Holding default. */
export function selectNativeDocumentDerivativeTarget(
  settings: Settings,
  actor: NativeDocumentDerivativeActor,
): Holding {
  if (
    !identifier(actor.holdingId) ||
    !text(actor.holdingSlug, 128) ||
    !/^[a-z0-9_-]+$/.test(actor.holdingSlug) ||
    !identifier(actor.companyId)
  )
    return unavailable('NATIVE_DOCUMENT_DERIVATIVE_REQUEST_INVALID', 'Use one bounded Files document derivative request.');
  const target = settings.holdings.find(
    holding => holding.holdingId === actor.holdingId && holding.holdingSlug === actor.holdingSlug,
  );
  if (!target) return unavailable('NATIVE_DOCUMENT_DERIVATIVE_TARGET_UNAVAILABLE');
  if (target.companyId !== actor.companyId)
    return unavailable('NATIVE_DOCUMENT_DERIVATIVE_COMPANY_MISMATCH');
  return target;
}

/** POST with an explicit Host header; fetch forbids overriding Host. */
const postBody: NativeDocumentDerivativeTransport = (url, headers, body, timeoutMs) =>
  new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as import('node:http').ProxyEnv,
    });
    const outgoing = httpRequest(
      url,
      {
        method: 'POST',
        agent,
        headers: { ...headers, 'content-length': String(body.length) },
        signal: AbortSignal.timeout(timeoutMs),
        maxHeaderSize: 8192,
      },
      incoming => {
        const chunks: Buffer[] = [];
        incoming.on('data', chunk => chunks.push(Buffer.from(chunk)));
        incoming.on('end', () => {
          agent.destroy();
          const textBody = Buffer.concat(chunks).toString('utf8');
          let value: unknown = null;
          try {
            value = textBody ? JSON.parse(textBody) : null;
          } catch {
            value = null;
          }
          resolve({ status: incoming.statusCode ?? 502, value });
        });
        incoming.on('error', error => {
          agent.destroy();
          reject(error);
        });
      },
    );
    outgoing.on('error', error => {
      agent.destroy();
      reject(error);
    });
    outgoing.end(body);
  });
export const nativeDocumentDerivativeHttpTransport: NativeDocumentDerivativeTransport = postBody;

/** Create a client with an injectable transport for contract tests. */
export function createNativeDocumentDerivativeClient(
  config: unknown,
  transport: NativeDocumentDerivativeTransport = postBody,
) {
  const settings = parseNativeDocumentDerivativeConfig(config);
  return {
    async save(
      actor: NativeDocumentDerivativeActor,
      attachmentId: string,
      input: NativeDocumentDerivativeInput,
      key: string,
      options: NativeDocumentDerivativeOptions = {},
    ): Promise<{ id: string; page: number }> {
      const requestInvalid = (): never =>
        unavailable('NATIVE_DOCUMENT_DERIVATIVE_REQUEST_INVALID', 'Use one bounded Files document derivative request.');
      if (!/^[A-Za-z0-9:_.-]{8,180}$/.test(key))
        throw new ApiError(422, 'COMMAND_KEY_REQUIRED', 'A valid Idempotency-Key is required.');
      if (!identifier(attachmentId))
        throw new ApiError(404, 'DOCUMENT_NOT_FOUND', 'The original document is unavailable or changed.');
      if (
        !Number.isInteger(input.page) ||
        !Number.isInteger(input.pageCount) ||
        input.page < 1 ||
        input.page > input.pageCount ||
        input.pageCount > 20 ||
        !(input.bytes instanceof ArrayBuffer) ||
        input.bytes.byteLength > MAX_PAGE_BYTES
      )
        throw new ApiError(422, 'DOCUMENT_PAGE_LIMIT', 'Use up to 20 pages, each at most 2 MB.');
      const bytes = new Uint8Array(input.bytes);
      if (bytes[0] !== 0xff || bytes[1] !== 0xd8)
        throw new ApiError(422, 'PAGE_TYPE', 'Rendered pages must be JPEG images.');
      if (typeof input.originalChecksum !== 'string' || input.originalChecksum.length > 200)
        throw new ApiError(422, 'ATTACHMENT_REQUEST_INVALID', 'Review the file request.');
      if (!identifier(actor.userId) || !identifier(actor.assignmentId)) requestInvalid();
      if (options.cookie && new TextEncoder().encode(options.cookie).length > 8192) requestInvalid();
      const target = selectNativeDocumentDerivativeTarget(settings, actor);
      const url = new URL(
        `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/attachments/${encodeURIComponent(attachmentId)}/derivatives`,
        settings.base,
      );
      url.searchParams.set('page', String(input.page));
      url.searchParams.set('total', String(input.pageCount));
      url.searchParams.set('original', input.originalChecksum);
      let response: { status: number; value: unknown };
      try {
        response = await transport(
          url,
          {
            host: target.host,
            origin: target.origin,
            'content-type': 'application/octet-stream',
            'idempotency-key': key,
            'x-erpx-context-company': actor.companyId,
            'x-erpx-context-user': actor.userId,
            'x-erpx-context-assignment': actor.assignmentId,
            ...(actor.branchId ? { 'x-erpx-workspace-branch': actor.branchId } : {}),
            ...(actor.departmentId ? { 'x-erpx-workspace-department': actor.departmentId } : {}),
            ...(options.cookie ? { cookie: options.cookie } : {}),
          },
          Buffer.from(input.bytes),
          settings.timeoutMs,
        );
      } catch {
        return unavailable();
      }
      if (response.status === 200) {
        const value = response.value;
        if (
          !object(value) ||
          !exactKeys(value, ['id', 'page']) ||
          !identifier(value.id) ||
          value.page !== input.page
        )
          return unavailable('NATIVE_DOCUMENT_DERIVATIVE_RESPONSE_INVALID', 'The native Files document derivative reply was invalid.');
        return { id: String(value.id), page: input.page };
      }
      const errorValue: unknown = response.value;
      const error = object(errorValue) && object(errorValue.error) ? errorValue.error : {};
      if (
        response.status >= 400 &&
        response.status < 600 &&
        text(error.code, 100) &&
        text(error.message, 300)
      )
        throw new ApiError(response.status, String(error.code), String(error.message));
      return unavailable();
    },
  };
}

/** Env-bound entry point used by the workplace derivatives route. */
export async function saveNativeDocumentPage(
  actor: NativeDocumentDerivativeActor,
  attachmentId: string,
  input: NativeDocumentDerivativeInput,
  key: string,
  options: NativeDocumentDerivativeOptions = {},
): Promise<{ id: string; page: number }> {
  const raw = process.env[ENV];
  if (!raw) return unavailable('NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_REQUIRED');
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable('NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_INVALID');
  }
  return createNativeDocumentDerivativeClient(value, options.transport).save(actor, attachmentId, input, key, options);
}
