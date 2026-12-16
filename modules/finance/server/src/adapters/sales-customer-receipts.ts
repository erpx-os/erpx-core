import 'server-only';
import type { AccountAccessContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';

const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function unavailable() {
  return new ApiError(503, 'NATIVE_FINANCE_UNAVAILABLE', 'The native Finance service is unavailable.');
}

function configuration(raw: string) {
  const invalid = () => new ApiError(503, 'NATIVE_FINANCE_CONFIGURATION_INVALID', 'Finance transport is misconfigured.');
  let config: { privateBaseUrl?: string; timeoutMs?: number } | null;
  let base: URL;
  try {
    config = JSON.parse(raw);
    if (typeof config?.privateBaseUrl !== 'string') throw invalid();
    base = new URL(config.privateBaseUrl);
  } catch {
    throw invalid();
  }
  const { timeoutMs } = config;
  const port = Number(base.port);
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) ||
      !base.port || reservedPorts.has(port) || (port >= 3200 && port <= 3299) ||
      base.origin !== config.privateBaseUrl || typeof timeoutMs !== 'number' ||
      !Number.isInteger(timeoutMs) || timeoutMs < 250 || timeoutMs > 30_000) {
    throw invalid();
  }
  return { base, timeoutMs };
}

/** Check an eligible Account assignment before selecting its Work context. */
export async function nativeSalesCustomerReceiptSourceEntry(
  { scope, requestHeaders }: Pick<AccountAccessContext, 'scope' | 'requestHeaders'>,
  assignment: { id: string; version?: number },
  receiptId: string,
): Promise<{ capability: 'finance.sales-posting'; purchasePurpose: 'history' } | null> {
  const version = assignment.version;
  if (version === undefined || !Number.isSafeInteger(version) || version < 1) return null;

  const host = requestHeaders.get('host');
  if (!host) throw new ApiError(404, 'NOT_FOUND', 'Not found.');
  const raw = process.env.ERPX_NATIVE_FINANCE_JOURNAL_CONFIG;
  if (raw === undefined) throw unavailable();
  const { base, timeoutMs } = configuration(raw);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(scope.holdingSlug)}/finance/sales/receipts/${encodeURIComponent(receiptId)}/source-entry`,
    base,
  );
  url.search = new URLSearchParams({
    companyId: scope.companyId,
    assignmentId: assignment.id,
    assignmentVersion: String(version),
  }).toString();
  const headers: Record<string, string> = { host, accept: 'application/json' };
  const cookie = requestHeaders.get('cookie');
  if (cookie) headers.cookie = cookie;
  if (scope.kind !== 'holding' && scope.branchSlug) headers['x-erpx-workspace-branch'] = scope.branchSlug;
  if (scope.kind === 'department') headers['x-erpx-workspace-department'] = scope.departmentSlug;

  let response: Response;
  try {
    response = await nativeRequest(url, { headers }, timeoutMs);
  } catch {
    throw unavailable();
  }
  const payload = await response.json().catch(() => null) as {
    data?: { eligible?: unknown };
    error?: { code?: string; message?: string };
  } | null;
  if (!response.ok) {
    throw new ApiError(
      response.status,
      payload?.error?.code ?? 'NATIVE_FINANCE_FAILED',
      payload?.error?.message ?? 'The Finance request failed.',
    );
  }
  if (typeof payload?.data?.eligible !== 'boolean') {
    throw new ApiError(503, 'NATIVE_FINANCE_RESPONSE_INVALID', 'The Finance response is invalid.');
  }
  return payload.data.eligible ? { capability: 'finance.sales-posting', purchasePurpose: 'history' } : null;
}
