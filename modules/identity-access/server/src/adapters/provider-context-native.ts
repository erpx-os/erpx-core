import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { providerContextSeed, type ProviderContextSeed, type ProviderContextSelection } from '@erpx/identity-access-ui/lib/provider-context';

/**
 * Native-only transport for the Platform provider-context read and selection.
 * The Axum owner router owns the session authority, the serializable Control
 * transaction, the source locks, the receipt/audit ledger and the CAS write.
 * There is no TypeScript SQL, transaction, plan or fallback.
 */
type Actor = Readonly<{
  userId: string;
  sessionId: string;
  audience?: string | null;
  publicHost?: string;
  origin?: string;
  selectedCookie?: string | null;
}>;

type Config = Readonly<{ base: string; host: string; holdingSlug: string; timeoutMs: number }>;

function configuration(): Config {
  const raw = process.env.ERPX_NATIVE_PROVIDER_CONTEXT_CONFIG;
  if (raw === undefined)
    throw new ApiError(503, 'PROVIDER_CONTEXT_UNAVAILABLE', 'The native Platform context service is not configured.');
  let value: Record<string, unknown>;
  try {
    value = JSON.parse(raw) as Record<string, unknown>;
  } catch {
    throw new ApiError(503, 'PROVIDER_CONTEXT_CONFIGURATION_INVALID', 'The native Platform context transport is misconfigured.');
  }
  let base: URL;
  try {
    base = new URL(String(value.privateBaseUrl));
  } catch {
    throw new ApiError(503, 'PROVIDER_CONTEXT_CONFIGURATION_INVALID', 'The native Platform context transport is misconfigured.');
  }
  const timeoutMs = value.timeoutMs;
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    typeof value.host !== 'string' || value.host.length === 0 ||
    typeof value.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug) ||
    !Number.isInteger(timeoutMs) || (timeoutMs as number) < 250 || (timeoutMs as number) > 30_000
  )
    throw new ApiError(503, 'PROVIDER_CONTEXT_CONFIGURATION_INVALID', 'The native Platform context transport is misconfigured.');
  return { base: base.origin, host: value.host, holdingSlug: value.holdingSlug, timeoutMs: timeoutMs as number };
}

function headers(config: Config, actor: Actor, remember: boolean): Record<string, string> {
  const publicHost = actor.publicHost ?? config.host;
  const values: Record<string, string> = {
    host: config.host,
    origin: actor.origin ?? `https://${publicHost}`,
    accept: 'application/json',
    'cache-control': 'no-cache',
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-session': actor.sessionId,
    'x-erpx-preference-host': publicHost,
  };
  if (actor.audience) values['x-erpx-preference-audience'] = actor.audience;
  if (actor.selectedCookie) values['x-erpx-assignment-platform'] = actor.selectedCookie;
  if (remember) values['x-erpx-provider-remember'] = '1';
  return values;
}

function parse(value: unknown): ProviderContextSeed {
  try {
    return providerContextSeed(value);
  } catch {
    throw new ApiError(503, 'PROVIDER_CONTEXT_RESPONSE_INVALID', 'The native Platform context reply was invalid.');
  }
}

async function reply(response: Response): Promise<ProviderContextSeed> {
  const payload = (await response.json().catch(() => null)) as
    | { data?: unknown; error?: { code?: string; message?: string } }
    | null;
  if (!response.ok) {
    throw new ApiError(
      response.status,
      payload?.error?.code ?? 'PROVIDER_CONTEXT_FAILED',
      payload?.error?.message ?? 'The Platform role could not be selected.',
    );
  }  return parse(payload?.data);
}

export async function nativeProviderContextRead(actor: Actor): Promise<ProviderContextSeed> {
  const config = configuration();
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(`/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/provider-context`, config.base),
      { method: 'GET', headers: headers(config, actor, false) },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'PROVIDER_CONTEXT_UNAVAILABLE', 'The native Platform context service is unavailable.');
  }
  return reply(response);
}

export async function nativeProviderContextSelect(
  actor: Actor,
  input: ProviderContextSelection,
  key: string,
  remember = false,
): Promise<ProviderContextSeed> {
  const config = configuration();
  const body = JSON.stringify(input);
  if (new TextEncoder().encode(body).length > 4096)
    throw new ApiError(413, 'REQUEST_TOO_LARGE', 'This request is too large.');
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(`/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/provider-context`, config.base),
      {
        method: 'POST',
        headers: { ...headers(config, actor, remember), 'content-type': 'application/json', 'idempotency-key': key },
        body,
      },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'PROVIDER_CONTEXT_UNAVAILABLE', 'The native Platform context service is unavailable.');
  }
  return reply(response);
}
