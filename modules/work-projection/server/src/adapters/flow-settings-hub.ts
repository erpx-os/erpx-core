import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { administrationAccess } from "@erpx/platform-runtime-server/public/administration";
import {appointmentOverview} from '@erpx/organization-server/public/department-authority-reads';
import { departmentFlowSettingsHistory } from "@erpx/organization-server/public/flow-settings-facts";
import { draftCompanyName } from "@erpx/organization-server/public/people-app-entrypoint-facts";
import { companyAuthority } from "@erpx/operations-server/public/staff-policy";
import { serviceTeamOptions } from "@erpx/support-server/public/service-team-options";
import { serviceCoverageSettingsHistory } from "@erpx/support-server/public/flow-settings-facts";
import { nativeActiveLeavePolicySettings } from "@erpx/people-payroll-server/public/native/native-leave-policies";
import { spendingSettingsHistory } from "@erpx/workflow-server/public/flow-settings-facts";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { createFlowSettingsHubQuery, type FlowSettingsHistoryRow } from "@erpx/work-projection-server/application/flow-settings-hub";

type Sender = (url: URL, init: { method: string; headers: Record<string, string> }, timeoutMs: number) => Promise<Response>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Readonly<{ origin: string; host: string; holdingSlug: string; holdingId: string }>[] }>;

const ENV = "ERPX_NATIVE_PEOPLE_PAYROLL_LEAVE_POLICIES_CONFIG";
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (): never => { throw new ApiError(503, "PEOPLE_PAYROLL_LEAVE_POLICIES_UNAVAILABLE", "The native leave-policy read is unavailable."); };
const record = (value: unknown): value is Record<string, unknown> => value !== null && typeof value === "object" && !Array.isArray(value);
const text = (value: unknown, max = 200): value is string => typeof value === "string" && value.length > 0 && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown): value is string => text(value) && !/[\u0000-\u001f/?#\\]/.test(value);
const slug = (value: unknown): value is string => text(value, 128) && /^[a-z0-9_-]+$/.test(value);

function configuration(raw = process.env[ENV]): Settings {
  if (raw === undefined) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return unavailable(); }
  if (!record(value) || !text(value.privateBaseUrl, 512) || typeof value.timeoutMs !== "number"
    || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000
    || !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64) return unavailable();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return unavailable(); }
  if (base.protocol !== "http:" || !["127.0.0.1", "[::1]"].includes(base.hostname) || !base.port
    || reservedPorts.has(Number(base.port)) || (Number(base.port) >= 3200 && Number(base.port) <= 3299)
    || base.username || base.password || base.origin !== value.privateBaseUrl) return unavailable();
  const holdings = value.holdings.map((item) => {
    if (!record(item) || !text(item.origin, 512) || !identifier(item.holdingId) || !slug(item.holdingSlug)) return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== "https:" || origin.origin !== item.origin || origin.username || origin.password) return unavailable();
    return { origin: item.origin, host: origin.host, holdingSlug: item.holdingSlug, holdingId: item.holdingId };
  });
  return { privateBaseUrl: value.privateBaseUrl, timeoutMs: value.timeoutMs, holdings };
}

/** Native leave-policy history read. The axum lane-10 owner serves
 * `GET .../people-payroll/leave-policy-history` on the same router and config
 * as the active read; this transport carries no SQL and no fallback. */
export async function nativeLeavePolicySettingsHistory(actor: WorkContext, send: Sender = nativeRequest): Promise<FlowSettingsHistoryRow[]> {
  const settings = configuration();
  if (!identifier(actor.holdingId) || !slug(actor.holdingSlug) || !identifier(actor.companyId)) return unavailable();
  const holding = settings.holdings.find((item) => item.holdingId === actor.holdingId && item.holdingSlug === actor.holdingSlug);
  if (!holding) return unavailable();
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/people-payroll/leave-policy-history`, settings.privateBaseUrl);
  let response: Response;
  try {
    response = await send(url, {
      method: "GET",
      headers: {
        host: holding.host,
        origin: holding.origin,
        accept: "application/json",
        "cache-control": "no-cache",
        "x-erpx-context-company": actor.companyId,
      },
    }, settings.timeoutMs);
  } catch { return unavailable(); }
  if (response.status !== 200) {
    if (response.status >= 400 && response.status < 500) {
      const payload = await response.json().catch((): unknown => null);
      const error = record(payload) && record(payload.error) ? payload.error : undefined;
      throw new ApiError(response.status, text(error?.code) ? String(error.code) : "PEOPLE_PAYROLL_LEAVE_POLICIES_FAILED",
        text(error?.message) ? String(error.message) : "The native leave-policy read was rejected.");
    }
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const body: unknown = await response.json().catch((): unknown => null);
  if (!Array.isArray(body)) return unavailable();
  return body.map((item) => {
    if (!record(item) || !text(item.title) || !Number.isSafeInteger(item.version) || !text(item.actor) || !Number.isSafeInteger(item.at) || !text(item.kind)) return unavailable();
    return { title: item.title, version: item.version as number, actor: item.actor, at: item.at as number, kind: item.kind };
  });
}

export function flowSettingsHub(actor: WorkContext, tab: string) {
  let db: SqlDatabase;
  return createFlowSettingsHubQuery({
    prepare: async () => { db = (await holdingResources(actor.holdingId)).write; },
    access: () => administrationAccess(actor),
    authority: () => appointmentOverview(db, actor),
    departmentHistory: ids => departmentFlowSettingsHistory(db, actor.companyId, ids),
    canManageLeave: () => companyAuthority(db, actor, "leave.policy.manage"),
    serviceOptions: () => serviceTeamOptions(db, actor),
    leavePolicies: () => nativeActiveLeavePolicySettings(actor),
    leaveHistory: () => nativeLeavePolicySettingsHistory(actor),
    serviceHistory: () => serviceCoverageSettingsHistory(db, actor.companyId),
    spendingHistory: () => spendingSettingsHistory(db, actor.companyId),
    companyName: async () => (await draftCompanyName(db, actor.companyId, actor.companyId))?.display_name ?? null,
  })(tab);
}
