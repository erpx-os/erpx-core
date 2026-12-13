import 'server-only';
import { createHash } from 'node:crypto';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { OwnerWriteConfig } from './native-owner-write';

/**
 * Canonical planning transport for the mounted native Agent read route.
 * Both the read bridge and the owner-write placeholder planning post a
 * closed kind plus caller values here; the axum owner resolves the kind
 * against its frozen registry and returns one exact static statement.
 * Every caller maps a failure here onto its own fail-closed error surface;
 * no caller SQL is accepted and no transport fallback exists.
 */

export type NativeAgentPlan = Readonly<{ sql: string; values: readonly unknown[] }>;

/** Rejected or malformed read-plan reply. `status` is set when the owner
 * answered at all; `invalid` marks a 200 reply that failed shape checks. */
export class NativeReadPlanError extends Error {
  readonly status?: number;
  readonly code?: string;
  readonly serverMessage?: string;
  readonly invalid: boolean;
  constructor(init: { status?: number; code?: string; serverMessage?: string; invalid?: boolean }) {
    super('The native Agent read plan was rejected.');
    this.name = 'NativeReadPlanError';
    this.status = init.status;
    this.code = init.code;
    this.serverMessage = init.serverMessage;
    this.invalid = init.invalid ?? false;
  }
}

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

/** Plan one allow-listed owner statement. Only the kind and caller values
 * cross the wire. Transport failures propagate to the caller bridge. */
export async function planNativeAgentRead(
  config: OwnerWriteConfig,
  kind: string,
  values: readonly unknown[] = [],
): Promise<NativeAgentPlan> {
  const key = 'agent-read-' + createHash('sha256')
    .update(kind).update('\u0000').update(JSON.stringify(values))
    .digest('hex').slice(0, 32);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/agent/read-plan`,
    config.privateBaseUrl,
  );
  // nativeRequest carries the exact Holding Host (global fetch forbids
  // overriding Host) and applies the configured timeout; fail closed.
  const response = await nativeRequest(url, {
    method: 'POST',
    headers: {
      host: new URL(config.origin).host,
      origin: config.origin,
      'content-type': 'application/json',
      accept: 'application/json',
      'cache-control': 'no-cache',
      'idempotency-key': key,
    },
    body: JSON.stringify({ kind, values }),
  }, config.timeoutMs);
  if (response.status !== 200) {
    const payload = await response.json().catch((): unknown => null);
    void response.body?.cancel().catch(() => undefined);
    const error = record(payload) && record(payload.error) ? payload.error : undefined;
    throw new NativeReadPlanError({
      status: response.status,
      code: typeof error?.code === 'string' ? error.code : undefined,
      serverMessage: typeof error?.message === 'string' ? error.message : undefined,
    });
  }
  const payload = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  const statements = data?.statements;
  if (!data || data.kind !== kind || !Array.isArray(statements) || statements.length !== 1)
    throw new NativeReadPlanError({ invalid: true });
  const statement = statements[0];
  if (
    !record(statement) ||
    typeof statement.sql !== 'string' ||
    statement.sql.length === 0 ||
    statement.sql.length > 16 * 1024 ||
    !Array.isArray(statement.values) ||
    statement.values.length !== values.length
  )
    throw new NativeReadPlanError({ invalid: true });
  return { sql: statement.sql, values: statement.values };
}
