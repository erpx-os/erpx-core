import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { requirePermission } from '@erpx/identity-access-server/public/iam-permissions';
import { hasPermission } from '@erpx/platform-contracts/permissions';
import { hasModuleAccess } from '@erpx/platform-catalogue/module-access';
type TalentRow = Record<string, string | number | null>;
type TalentPurchases = Record<
  string,
  { newWork: boolean; settleExisting: boolean; history: boolean; revision: string }
>;

type TalentDetailView = {
  application: TalentRow;
  history: TalentRow[];
  proposal: TalentRow | null;
  offer: TalentRow | null;
  handoff: TalentRow | null;
  actorId: string;
  canReview: true;
  canManageDocuments: boolean;
  offerDocumentsEditable: boolean;
  owners: TalentRow[];
  canWrite: boolean;
  purchases: TalentPurchases | undefined;
};

type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Configuration = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = () =>
  new ApiError(503, 'NATIVE_TALENT_DETAIL_UNAVAILABLE', 'The native Talent application detail read is unavailable.');
const configured = () =>
  new ApiError(503, 'NATIVE_TALENT_CONFIGURATION_INVALID', 'Talent transport is misconfigured.');
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const row = (value: unknown): value is TalentRow =>
  record(value) && Object.values(value).every((item) => item === null || ['string', 'number', 'boolean'].includes(typeof item));
const purchaseRecord = (value: unknown): boolean =>
  value === null ||
  (record(value) &&
    Object.keys(value).length === 4 &&
    Object.values(value).every(
      (control) =>
        record(control) &&
        typeof control.newWork === 'boolean' &&
        typeof control.settleExisting === 'boolean' &&
        typeof control.history === 'boolean' &&
        typeof control.revision === 'string',
    ));

function configuration(actor: WorkContext): { config: Configuration; host: string } {
  const raw = process.env.ERPX_NATIVE_TALENT_CONFIG;
  if (raw === undefined) throw unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw configured();
  }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || typeof value.timeoutMs !== 'number' ||
      !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000 ||
      !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64)
    throw configured();
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    throw configured();
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reserved.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  )
    throw configured();
  const holdings: Holding[] = [];
  const hosts = new Set<string>();
  for (const item of value.holdings) {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' ||
        typeof item.holdingId !== 'string')
      throw configured();
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      throw configured();
    }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug) || hosts.has(origin.host))
      throw configured();
    hosts.add(origin.host);
    holdings.push({ origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId });
  }
  const holding = holdings.find(
    (item) => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId,
  );
  if (!holding) throw unavailable();
  const host = new URL(holding.origin).host;
  if (!host) throw configured();
  return { config: { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings }, host };
}

function access(actor: WorkContext) {
  requirePermission(actor, 'records.read');
  if (!hasModuleAccess(actor.modules, 'talent'))
    throw new ApiError(403, 'MODULE_FORBIDDEN', 'Your current role cannot access Talent.');
  if (!hasPermission(actor, 'records.review'))
    throw new ApiError(403, 'TALENT_PRIVACY_FORBIDDEN', 'Candidate data requires Talent reviewer access.');
}

/**
 * Native application-detail page read (transport only). The mounted axum
 * owner returns the complete 12-field payload; this file only carries the
 * caller's resolved permission facts as headers, validates the payload
 * fail-closed, and maps wire-null purchases back to undefined. No
 * TypeScript SQL reader or composition remains for the detail payload.
 */
export async function nativeTalentDetailPage(actor: WorkContext, id: string): Promise<TalentDetailView> {
  access(actor);
  const { config, host } = configuration(actor);
  const headers: Record<string, string> = {
    host,
    accept: 'application/json',
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-actor': actor.userId,
    'x-erpx-talent-documents': hasPermission(actor, 'talent.documents.manage') ? '1' : '0',
    'x-erpx-talent-write': hasPermission(actor, 'records.write') ? '1' : '0',
  };
  if (actor.branchId) headers['x-erpx-context-branch'] = actor.branchId;
  if (actor.departmentId) headers['x-erpx-context-department'] = actor.departmentId;
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(
        `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/talent/applications/${encodeURIComponent(id)}/detail`,
        config.privateBaseUrl,
      ),
      { method: 'GET', headers },
      config.timeoutMs,
    );
  } catch {
    throw unavailable();
  }
  const body = (await response.json().catch(() => null)) as
    | { data?: unknown; error?: { code?: string; message?: string } }
    | null;
  if (!response.ok)
    throw new ApiError(
      response.status,
      typeof body?.error?.code === 'string' && body.error.code ? body.error.code : 'NATIVE_TALENT_DETAIL_UNAVAILABLE',
      typeof body?.error?.message === 'string' && body.error.message ? body.error.message : unavailable().message,
    );
  const data = body?.data;
  if (
    !record(data) || Object.keys(data).length !== 12 ||
    !row(data.application) || data.application.id !== id ||
    !Array.isArray(data.history) || !data.history.every(row) ||
    !(data.proposal === null || row(data.proposal)) ||
    !(data.offer === null || row(data.offer)) ||
    !(data.handoff === null || row(data.handoff)) ||
    data.actorId !== actor.userId || data.canReview !== true ||
    typeof data.canManageDocuments !== 'boolean' ||
    typeof data.offerDocumentsEditable !== 'boolean' ||
    !Array.isArray(data.owners) || !data.owners.every(row) ||
    typeof data.canWrite !== 'boolean' ||
    !purchaseRecord(data.purchases)
  )
    throw unavailable();
  return {
    application: data.application as TalentRow,
    history: data.history as TalentRow[],
    proposal: data.proposal as TalentRow | null,
    offer: data.offer as TalentRow | null,
    handoff: data.handoff as TalentRow | null,
    actorId: actor.userId,
    canReview: true,
    canManageDocuments: data.canManageDocuments,
    offerDocumentsEditable: data.offerDocumentsEditable,
    owners: data.owners as TalentRow[],
    canWrite: data.canWrite,
    purchases: data.purchases === null ? undefined : (data.purchases as TalentPurchases),
  };
}
