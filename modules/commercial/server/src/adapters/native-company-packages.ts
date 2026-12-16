import 'server-only';
import { Agent, request, type ProxyEnv } from 'node:http';
import { Readable } from 'node:stream';

export class NativeCompanyPackagesError extends Error {
  readonly code: string;
  readonly status?: number;
  constructor(code: string, status?: number, message?: string) {
    super(message ?? 'The native Commercial package request could not be completed.');
    this.name = 'NativeCompanyPackagesError';
    this.code = code;
    this.status = status;
  }
}

/** Fresh bounded socket; bypasses patched fetch/HMR and ambient proxies. */
export function directHttp(
  method: 'GET' | 'POST',
  url: URL,
  headers: Headers,
  body: string | undefined,
  signal: AbortSignal,
): Promise<Response> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as ProxyEnv,
    });
    const outgoing = request(
      url,
      { method, agent, headers: { ...Object.fromEntries(headers), ...(body === undefined ? {} : { 'content-length': String(Buffer.byteLength(body)) }) }, signal, maxHeaderSize: 8192 },
      (incoming) => {
        incoming.once('close', () => agent.destroy());
        try {
          const status = incoming.statusCode ?? 502;
          const values = new Headers();
          for (let index = 0; index < incoming.rawHeaders.length; index += 2)
            values.append(incoming.rawHeaders[index]!, incoming.rawHeaders[index + 1]!);
          resolve(
            new Response(Readable.toWeb(incoming) as unknown as ReadableStream<Uint8Array>, {
              status: status >= 200 && status <= 599 ? status : 502,
              headers: values,
            }),
          );
        } catch (error) {
          incoming.destroy();
          agent.destroy();
          reject(error);
        }
      },
    );
    outgoing.once('error', (error) => {
      agent.destroy();
      reject(error);
    });
    outgoing.end(body);
  });
}

export function nativeCompanyPackagesFailure(
  error: unknown,
): { status: number; code: string; message: string } | undefined {
  if (!(error instanceof NativeCompanyPackagesError)) return undefined;
  if (error.code === 'NATIVE_COMMERCIAL_CONTEXT_CHANGED')
    return {
      status: 409,
      code: 'WORK_CONTEXT_CHANGED',
      message: 'Your Provider context changed. Reload and review before retrying.',
    };
  if (error.status === 401)
    return { status: 401, code: 'UNAUTHENTICATED', message: 'Sign in to continue.' };
  if (error.status === 403)
    return {
      status: 403,
      code: error.code === 'NATIVE_COMMERCIAL_UNAVAILABLE' ? 'FORBIDDEN' : error.code,
      message: error.message,
    };
  if (error.status === 404)
    return { status: 404, code: 'NOT_FOUND', message: 'Packages not found in this scope.' };
  if (error.status === 409)
    return { status: 409, code: error.code, message: error.message };
  if (error.status === 422)
    return { status: 422, code: error.code, message: error.message };
  if (error.status === 503)
    return {
      status: 503,
      code: 'NATIVE_COMMERCIAL_UNAVAILABLE',
      message: 'The native Commercial package service is unavailable.',
    };
  if (
    error.code === 'NATIVE_COMMERCIAL_CONFIGURATION_INVALID' ||
    error.code === 'NATIVE_COMMERCIAL_AUTHORITY_INVALID' ||
    error.code === 'NATIVE_COMMERCIAL_COOKIE_LIMIT' ||
    error.code === 'NATIVE_COMMERCIAL_RESPONSE_INVALID' ||
    error.code === 'NATIVE_COMMERCIAL_RESPONSE_LIMIT'
  )
    return {
      status: 503,
      code: 'NATIVE_COMMERCIAL_UNAVAILABLE',
      message: 'The native Commercial package reader is unavailable.',
    };
  if (error.code === 'NATIVE_COMMERCIAL_REQUEST_INVALID')
    return {
      status: 422,
      code: 'COMMERCIAL_REQUEST_INVALID',
      message: 'Review the Company package request.',
    };
  return undefined;
}
