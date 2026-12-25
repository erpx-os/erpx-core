import {request} from 'node:http';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';

export type NativeCountCommandResult = {id: string; status: string; version: number; journalId?: string | null};

type HoldingTarget = {origin: string; holdingSlug: string; holdingId: string};
type Settings = {privateBaseUrl: string; timeoutMs: number; holdings: HoldingTarget[]};

function requiredError(): ApiError {
  return new ApiError(503, 'NATIVE_INVENTORY_COUNT_REQUIRED', 'The native stock Count command is required.');
}

function settings(): Settings {
  const raw = process.env.ERPX_NATIVE_INVENTORY_COUNT_COMMAND_CONFIG ?? process.env.ERPX_NATIVE_INVENTORY_COUNT_CONFIG;
  if (!raw) throw requiredError();
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    throw requiredError();
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw requiredError();
  const value = parsed as Record<string, unknown>;
  const privateBaseUrl = value.privateBaseUrl;
  const timeoutMs = value.timeoutMs;
  if (typeof privateBaseUrl !== 'string' || !privateBaseUrl) throw requiredError();
  let base: URL;
  try {
    base = new URL(privateBaseUrl);
  } catch {
    throw requiredError();
  }
  if (base.protocol !== 'http:' || base.username || base.password || base.search || base.hash) throw requiredError();
  if (!['127.0.0.1', 'localhost'].includes(base.hostname)) throw requiredError();
  const port = base.port ? Number(base.port) : 80;
  if (!Number.isInteger(port) || port < 1 || port > 65535 || port === 3000 || port === 3001 || port === 8080 || (port >= 3200 && port <= 3299)) throw requiredError();
  if (typeof timeoutMs !== 'number' || !Number.isInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 30000) throw requiredError();
  if (!Array.isArray(value.holdings) || value.holdings.length < 1) throw requiredError();
  const holdings: HoldingTarget[] = [];
  for (const entry of value.holdings) {
    if (!entry || typeof entry !== 'object' || Array.isArray(entry)) throw requiredError();
    const holding = entry as Record<string, unknown>;
    const origin = holding.origin;
    const holdingSlug = holding.holdingSlug;
    const holdingId = holding.holdingId;
    if (typeof origin !== 'string' || typeof holdingSlug !== 'string' || typeof holdingId !== 'string') throw requiredError();
    if (!origin || !holdingSlug || !holdingId) throw requiredError();
    let parsedOrigin: URL;
    try {
      parsedOrigin = new URL(origin);
    } catch {
      throw requiredError();
    }
    if (parsedOrigin.protocol !== 'https:' || !parsedOrigin.hostname.includes('.') || parsedOrigin.username || parsedOrigin.password || parsedOrigin.search || parsedOrigin.hash || parsedOrigin.pathname !== '/') throw requiredError();
    holdings.push({origin: `https://${parsedOrigin.host}`, holdingSlug, holdingId});
  }
  return {privateBaseUrl: privateBaseUrl.replace(/\/+$/, ''), timeoutMs, holdings};
}

function targetFor(actor: WorkContext, config: Settings): HoldingTarget {
  const target = config.holdings.find((holding) => holding.holdingSlug === actor.holdingSlug && holding.holdingId === actor.holdingId)
    ?? config.holdings.find((holding) => holding.holdingSlug === actor.holdingSlug);
  if (!target) throw requiredError();
  return target;
}

function normalizeInput(input: unknown): unknown {
  if (!input || typeof input !== 'object' || Array.isArray(input)) return input;
  const body = {...input} as Record<string, unknown>;
  if (Array.isArray(body.lines)) {
    body.lines = body.lines.map((line) => {
      if (!line || typeof line !== 'object' || Array.isArray(line)) return line;
      const next = {...line} as Record<string, unknown>;
      if (Array.isArray(next.allocations)) {
        next.allocations = next.allocations.map((allocation) => {
          if (!allocation || typeof allocation !== 'object' || Array.isArray(allocation)) return allocation;
          const clean = {...allocation} as Record<string, unknown>;
          if (clean.manufacturedDate === '') delete clean.manufacturedDate;
          if (clean.expiryDate === '') delete clean.expiryDate;
          return clean;
        });
      }
      return next;
    });
  }
  return body;
}

function post(config: Settings, target: HoldingTarget, actor: WorkContext, path: string, body: unknown, key: string): Promise<unknown> {
  const base = new URL(config.privateBaseUrl);
  const host = new URL(target.origin).host;
  const payload = JSON.stringify(normalizeInput(body));
  const headers: Record<string, string> = {
    host,
    origin: target.origin,
    'content-type': 'application/json',
    accept: 'application/json',
    'content-length': String(Buffer.byteLength(payload)),
    'idempotency-key': key,
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-company': actor.companyId,
  };
  if (actor.authority) {
    headers['x-erpx-context-revision'] = String(actor.authority.revision);
    headers['x-erpx-context-assignment-version'] = String(actor.authority.assignmentVersion);
  }
  return new Promise((resolve, reject) => {
    const req = request({
      protocol: 'http:',
      hostname: base.hostname,
      port: base.port || 80,
      method: 'POST',
      path,
      headers,
      timeout: config.timeoutMs,
    }, (res) => {
      const chunks: Buffer[] = [];
      res.on('data', (chunk: Buffer) => chunks.push(chunk));
      res.on('error', () => reject(new ApiError(503, 'NATIVE_INVENTORY_COUNT_UNAVAILABLE', 'The native stock Count command is unavailable.')));
      res.on('end', () => {
        let parsed: unknown;
        try {
          parsed = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        } catch {
          reject(new ApiError(res.statusCode ?? 502, 'INVENTORY_COUNT_RESPONSE_INVALID', 'The native stock Count command returned an invalid response.'));
          return;
        }
        if (res.statusCode && res.statusCode >= 200 && res.statusCode < 300) {
          resolve(parsed);
          return;
        }
        const error = parsed && typeof parsed === 'object' && !Array.isArray(parsed) ? (parsed as Record<string, unknown>).error : undefined;
        const code = error && typeof error === 'object' && !Array.isArray(error) && typeof (error as Record<string, unknown>).code === 'string'
          ? (error as Record<string, unknown>).code as string
          : 'NATIVE_INVENTORY_COUNT_UNAVAILABLE';
        const message = error && typeof error === 'object' && !Array.isArray(error) && typeof (error as Record<string, unknown>).message === 'string'
          ? (error as Record<string, unknown>).message as string
          : 'The native stock Count command is unavailable.';
        reject(new ApiError(res.statusCode ?? 502, code, message));
      });
    });
    req.on('timeout', () => req.destroy(new ApiError(503, 'NATIVE_INVENTORY_COUNT_UNAVAILABLE', 'The native stock Count command is unavailable.')));
    req.on('error', (error) => {
      if (error instanceof ApiError) reject(error);
      else reject(new ApiError(503, 'NATIVE_INVENTORY_COUNT_UNAVAILABLE', 'The native stock Count command is unavailable.'));
    });
    req.end(payload);
  });
}

function resultOf(parsed: unknown): NativeCountCommandResult {
  const data = parsed && typeof parsed === 'object' && !Array.isArray(parsed) ? (parsed as Record<string, unknown>).data : undefined;
  if (!data || typeof data !== 'object' || Array.isArray(data)) throw new ApiError(502, 'INVENTORY_COUNT_RESPONSE_INVALID', 'The native stock Count command returned an invalid response.');
  const value = data as Record<string, unknown>;
  if (typeof value.id !== 'string' || !value.id || typeof value.status !== 'string' || !value.status || typeof value.version !== 'number' || !Number.isInteger(value.version)) {
    throw new ApiError(502, 'INVENTORY_COUNT_RESPONSE_INVALID', 'The native stock Count command returned an invalid response.');
  }
  const result: NativeCountCommandResult = {id: value.id, status: value.status, version: value.version};
  if (typeof value.journalId === 'string') result.journalId = value.journalId;
  else if (value.journalId === null) result.journalId = null;
  return result;
}

export async function nativeCountCommandSave(actor: WorkContext, id: string | null, input: unknown, key: string): Promise<NativeCountCommandResult> {
  const config = settings();
  const target = targetFor(actor, config);
  const path = id
    ? `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/stock-counts/${encodeURIComponent(id)}`
    : `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/stock-counts`;
  return resultOf(await post(config, target, actor, path, input, key));
}

export async function nativeCountCommandTransition(actor: WorkContext, id: string, action: string, input: unknown, key: string): Promise<NativeCountCommandResult> {
  const config = settings();
  const target = targetFor(actor, config);
  const path = `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/stock-counts/${encodeURIComponent(id)}/${encodeURIComponent(action)}`;
  return resultOf(await post(config, target, actor, path, input, key));
}
