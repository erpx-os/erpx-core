import 'server-only';
import { Agent, request as httpRequest } from 'node:http';

/**
 * Native Commerce wave2 warehouse-master transport. A thin private fetch client
 * that forwards the exact registered Holding Host/Origin, one deterministic
 * Idempotency-Key and the caller identity to the Commerce axum command route
 * and validates the exact acknowledgement. No SQL, no fallback writer: missing
 * or malformed configuration fails closed.
 */
type Holding = Readonly<{
  host: string;
  holdingSlug: string;
  origin: string;
  holdingId?: string;
  companyId?: string;
}>;
type NativeConfig = Readonly<{
  base: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;

class NativeCommerceWave2Error extends Error {
  readonly code: string;
  readonly status: number;
  constructor(code: string, status: number, message: string) {
    super(message);
    this.name = 'NativeCommerceWave2Error';
    this.code = code;
    this.status = status;
  }
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

function invalidConfig(): never {
  throw new NativeCommerceWave2Error(
    'COMMERCE_WAVE2_CONFIGURATION_INVALID',
    503,
    'The native Commerce warehouse transport is misconfigured.',
  );
}

function holding(value: unknown): Holding {
  if (!isRecord(value)) invalidConfig();
  const entry = value as Record<string, unknown>;
  let origin: URL;
  try {
    origin = new URL(String(entry.origin));
  } catch {
    return invalidConfig();
  }
  if (
    origin.protocol !== 'https:' ||
    typeof entry.host !== 'string' ||
    entry.host !== origin.host ||
    typeof entry.holdingSlug !== 'string' ||
    !/^[a-z0-9_-]{1,128}$/.test(entry.holdingSlug) ||
    (entry.holdingId !== undefined &&
      (typeof entry.holdingId !== 'string' || !entry.holdingId || entry.holdingId.length > 200)) ||
    (entry.companyId !== undefined &&
      (typeof entry.companyId !== 'string' || !entry.companyId || entry.companyId.length > 200))
  )
    invalidConfig();
  return {
    host: entry.host as string,
    holdingSlug: entry.holdingSlug as string,
    origin: origin.origin,
    ...(typeof entry.holdingId === 'string' ? { holdingId: entry.holdingId } : {}),
    ...(typeof entry.companyId === 'string' ? { companyId: entry.companyId } : {}),
  };
}

function config(): NativeConfig {
  const raw = process.env.ERPX_NATIVE_COMMERCE_WAVE2_CONFIG;
  if (raw === undefined)
    throw new NativeCommerceWave2Error(
      'COMMERCE_WAVE2_UNAVAILABLE',
      503,
      'The native Commerce warehouse service is not configured.',
    );
  let value: {
    privateBaseUrl?: unknown;
    host?: unknown;
    holdingSlug?: unknown;
    origin?: unknown;
    timeoutMs?: unknown;
    holdings?: unknown;
  };
  try {
    value = JSON.parse(raw) as typeof value;
  } catch {
    throw new NativeCommerceWave2Error(
      'COMMERCE_WAVE2_CONFIGURATION_INVALID',
      503,
      'The native Commerce warehouse transport is misconfigured.',
    );
  }
  let base: URL;
  try {
    base = new URL(String(value.privateBaseUrl));
  } catch {
    return invalidConfig();
  }
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !Number.isInteger(value.timeoutMs) ||
    (value.timeoutMs as number) < 250 ||
    (value.timeoutMs as number) > 30_000
  )
    invalidConfig();
  let holdings: Holding[];
  if (Array.isArray(value.holdings)) {
    if (value.holdings.length < 1 || value.holdings.length > 64) invalidConfig();
    holdings = (value.holdings as unknown[]).map(holding);
  } else {
    holdings = [holding(value)];
  }
  const targets = new Set<string>();
  const identities = new Set<string>();
  for (const entry of holdings) {
    const key = JSON.stringify([entry.host, entry.holdingSlug]);
    if (targets.has(key)) invalidConfig();
    targets.add(key);
    if (entry.holdingId !== undefined) {
      const identity = JSON.stringify([entry.holdingId, entry.holdingSlug]);
      if (identities.has(identity)) invalidConfig();
      identities.add(identity);
    }
  }
  return {
    base: base.origin,
    timeoutMs: value.timeoutMs as number,
    holdings,
  };
}

function target(cfg: NativeConfig, fields: NativeWarehouseSaveFields): Holding {
  const matches = cfg.holdings.filter(
    entry =>
      (entry.holdingId === undefined || entry.holdingId === fields.holdingId) &&
      entry.holdingSlug === fields.holdingSlug &&
      (entry.companyId === undefined || entry.companyId === fields.companyId),
  );
  if (matches.length === 1) return matches[0]!;
  if (
    matches.length === 0 &&
    cfg.holdings.length === 1 &&
    cfg.holdings[0]!.holdingId === undefined &&
    cfg.holdings[0]!.companyId === undefined
  )
    return cfg.holdings[0]!;
  throw new NativeCommerceWave2Error(
    'WORK_CONTEXT_CHANGED',
    409,
    'The selected Holding is unavailable.',
  );
}

type NativeWarehouseSaveFields = Readonly<{
  id: string | null;
  record: string;
  companyId: string;
  branchId: string;
  code: string;
  name: string;
  status: string;
  now: number;
  actorId: string;
  holdingId?: string;
  holdingSlug?: string;
}>;


/** Post with an explicit Host header; fetch forbids overriding Host. */
function post(
  url: URL,
  headers: Record<string, string>,
  body: string,
  timeoutMs: number,
): Promise<{ status: number; value: unknown }> {
  return new Promise((resolve, reject) => {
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
        headers: { ...headers, 'content-length': String(Buffer.byteLength(body)) },
        signal: AbortSignal.timeout(timeoutMs),
        maxHeaderSize: 8192,
      },
      incoming => {
        const chunks: Buffer[] = [];
        incoming.on('data', chunk => chunks.push(Buffer.from(chunk)));
        incoming.on('end', () => {
          agent.destroy();
          const text = Buffer.concat(chunks).toString('utf8');
          let value: unknown = null;
          try { value = text ? JSON.parse(text) : null; } catch { value = null; }
          resolve({ status: incoming.statusCode ?? 502, value });
        });
        incoming.on('error', error => { agent.destroy(); reject(error); });
      },
    );
    outgoing.on('error', error => { agent.destroy(); reject(error); });
    outgoing.end(body);
  });
}

/** Commit one warehouse master write through the native axum command route. */
export async function nativeWarehouseSave(
  fields: NativeWarehouseSaveFields,
  idempotencyKey: string,
): Promise<{ id: string; companyId: string }> {
  const cfg = config();
  const selected = target(cfg, fields);
  const { holdingId: _holdingId, holdingSlug: _holdingSlug, ...payload } = fields;
  let reply: { status: number; value: unknown };
  try {
    reply = await post(
      new URL(
        `/api/v1/holdings/${encodeURIComponent(selected.holdingSlug)}/commerce/warehouse-save`,
        cfg.base,
      ),
      {
        host: selected.host,
        origin: selected.origin,
        accept: 'application/json',
        'content-type': 'application/json',
        'idempotency-key': idempotencyKey,
        'x-erpx-context-user': fields.actorId,
      },
      JSON.stringify(payload),
      cfg.timeoutMs,
    );
  } catch {
    throw new NativeCommerceWave2Error(
      'COMMERCE_WAVE2_UNAVAILABLE',
      503,
      'The native Commerce warehouse service is unavailable.',
    );
  }
  const value = reply.value;
  if (reply.status !== 200) {
    const error = isRecord(value) && isRecord(value.error) ? value.error : {};
    throw new NativeCommerceWave2Error(
      typeof error.code === 'string' ? error.code : 'COMMERCE_WAREHOUSE_SAVE_FAILED',
      reply.status,
      typeof error.message === 'string' ? error.message : 'The warehouse could not be saved.',
    );
  }
  // The warehouse route replies with the owner acknowledgement directly; some
  // earlier native routes wrapped it under data. Accept both exact shapes.
  const data = isRecord(value) && isRecord(value.data) ? value.data : value;
  if (
    !isRecord(data) ||
    typeof data.id !== 'string' ||
    typeof data.companyId !== 'string'
  )
    throw new NativeCommerceWave2Error(
      'COMMERCE_WAVE2_RESPONSE_INVALID',
      503,
      'The native Commerce acknowledgement was invalid.',
    );
  return { id: data.id, companyId: data.companyId };
}
