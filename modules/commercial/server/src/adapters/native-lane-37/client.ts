import "server-only";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";

/**
 * Strict private transport for the lane 37 Commercial seat-history owner read.
 * The axum owner executes all four retired TypeScript statement reads with sqlx,
 * projects the typed rows and derives the Holding seat meter. This bridge emits
 * no SQL, accepts no SQL from a caller and never falls back to a local reader:
 * a missing/malformed configuration, transport failure, non-200 response or
 * malformed payload fails closed with an explicit 503.
 */
type SeatInterval = [number, number];
type HoldingSeatMeter = {
  coverage: "measured" | "unavailable";
  users: { userId: string; intervals: SeatInterval[] }[];
};
type SeatHistoryRows = {
  historyStartedAt: number | null;
  assignments: {
    readonly eventId: number;
    readonly assignmentId: string;
    readonly capturedAt: number;
    readonly present: boolean;
    readonly stateJson: string | null;
  }[];
  members: {
    readonly eventId: number;
    readonly companyId: string;
    readonly userId: string;
    readonly capturedAt: number;
    readonly present: boolean;
    readonly stateJson: string | null;
  }[];
  roles: {
    readonly eventId: number;
    readonly companyId: string;
    readonly roleId: string;
    readonly capturedAt: number;
    readonly present: boolean;
    readonly stateJson: string | null;
  }[];
};
type NativeSeatHistory = { rows: SeatHistoryRows; meter: HoldingSeatMeter };

export type ProjectionFacts = {
  snapshots: {
    holdingId: string;
    aiCoverage: string;
    storageCoverage: string;
    seatCoverage: string;
    seatSourceCount: number;
    unreconciledOriginals: number;
    activeSeatCount: number | null;
    activeSeatObservedAt: number | null;
  }[];
  sourceRows: {
    holdingId: string;
    month: string;
    sourceKey: string;
    companyId: string;
    companyName: string;
    branchId: string | null;
    branchName: string | null;
    meterKind: string;
    fundingSource: string;
    pricingStatus: string;
    quantity: number;
    inputTokens: number;
    outputTokens: number;
    averageDailyBytes: number;
    activeAtPeriodEnd: boolean;
    requestStatus: string | null;
    gatewayStatus: string | null;
    provider: string | null;
    model: string | null;
    unitsJson: string | null;
    costStatus: string;
    verifiedCostSatang: number | null;
    costEvidenceKey: string | null;
    costReconciledAt: number | null;
    activeFrom: number | null;
    activeUntil: number | null;
    byteMilliseconds: string | null;
  }[];
  currentSnapshots: {
    holdingId: string;
    activeSeatCount: number | null;
    activeSeatObservedAt: number | null;
  }[];
};

export type SeatSummaryFacts = {
  snapshot: {
    snapshotId: string;
    seatCoverage: string;
    seatSourceCount: number;
  } | null;
  rows: { intervalsJson: string; snapshotId: string }[];
};

type Holding = Readonly<{
  origin: string;
  host: string;
  holdingId: string;
  holdingSlug: string;
  companyId?: string;
}>;
type Config = Readonly<{ base: string; timeoutMs: number; holdings: readonly Holding[] }>;

/** The caller's trusted Holding identity. A target is never inferred from a
 * bare slug or from the first configured Holding: both ids must match. */
export type Lane37Actor = Pick<WorkContext, "holdingId" | "holdingSlug"> &
  Partial<Pick<WorkContext, "companyId">>;

const ENV = "ERPX_NATIVE_LANE37_COMMERCIAL_CONFIG";
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

const unavailable = (code = "LANE37_READ_UNAVAILABLE"): never => {
  throw new ApiError(503, code, "The native Commercial seat-history read is unavailable.");
};
const object = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);
const text = (value: unknown, max = 8192): value is string =>
  typeof value === "string" && new TextEncoder().encode(value).length <= max;
const integer = (value: unknown, max = 9_007_199_254_740_991): value is number =>
  typeof value === "number" && Number.isSafeInteger(value) && value >= 0 && value <= max;
const stateJson = (value: unknown): value is string | null => value === null || text(value, 65536);
const slug = (value: unknown): value is string => text(value, 128) && /^[a-z0-9_-]+$/.test(value as string);
const month = (value: unknown): value is string => text(value, 7) && /^\d{4}-(0[1-9]|1[0-2])$/.test(value as string);
const nullableText = (value: unknown, max = 8192): value is string | null => value === null || text(value, max);
const nullableInteger = (value: unknown): value is number | null => value === null || integer(value);

/** Resolve the exact registered target for the caller's WorkContext. No bare
 * slug, no configuration order and no first-holding default is consulted. */
function selectTarget(cfg: Config, actor: Lane37Actor): Holding {
  if (
    !object(actor) ||
    !text(actor.holdingId, 200) ||
    actor.holdingId.length === 0 ||
    !slug(actor.holdingSlug) ||
    !(actor.companyId === undefined || text(actor.companyId, 200))
  )
    return unavailable("LANE37_INPUT_INVALID");
  const target = cfg.holdings.find(
    (holding) =>
      holding.holdingId === actor.holdingId && holding.holdingSlug === actor.holdingSlug,
  );
  if (!target) return unavailable("LANE37_TARGET_UNAVAILABLE");
  return target;
}

/** Strict projection-facts validator: no field is coerced or defaulted. */
function parseProjectionFacts(value: unknown): value is ProjectionFacts {
  if (
    !object(value) ||
    !Array.isArray(value.snapshots) ||
    !Array.isArray(value.sourceRows) ||
    !Array.isArray(value.currentSnapshots)
  )
    return false;
  const snapshot = (row: unknown): boolean =>
    object(row) &&
    text(row.holdingId, 200) &&
    text(row.aiCoverage, 40) &&
    text(row.storageCoverage, 40) &&
    text(row.seatCoverage, 40) &&
    integer(row.seatSourceCount) &&
    integer(row.unreconciledOriginals) &&
    nullableInteger(row.activeSeatCount) &&
    nullableInteger(row.activeSeatObservedAt);
  const meter = (row: unknown): boolean =>
    object(row) &&
    text(row.holdingId, 200) &&
    month(row.month) &&
    text(row.sourceKey, 200) &&
    text(row.companyId, 200) &&
    text(row.companyName, 200) &&
    nullableText(row.branchId, 200) &&
    nullableText(row.branchName, 200) &&
    text(row.meterKind, 40) &&
    text(row.fundingSource, 40) &&
    text(row.pricingStatus, 40) &&
    integer(row.quantity) &&
    integer(row.inputTokens) &&
    integer(row.outputTokens) &&
    integer(row.averageDailyBytes) &&
    typeof row.activeAtPeriodEnd === "boolean" &&
    nullableText(row.requestStatus, 40) &&
    nullableText(row.gatewayStatus, 40) &&
    nullableText(row.provider, 200) &&
    nullableText(row.model, 200) &&
    nullableText(row.unitsJson, 65536) &&
    text(row.costStatus, 40) &&
    nullableInteger(row.verifiedCostSatang) &&
    nullableText(row.costEvidenceKey, 200) &&
    nullableInteger(row.costReconciledAt) &&
    nullableInteger(row.activeFrom) &&
    nullableInteger(row.activeUntil) &&
    nullableText(row.byteMilliseconds, 200);
  const current = (row: unknown): boolean =>
    object(row) &&
    text(row.holdingId, 200) &&
    nullableInteger(row.activeSeatCount) &&
    nullableInteger(row.activeSeatObservedAt);
  return (
    value.snapshots.every(snapshot) &&
    value.sourceRows.every(meter) &&
    value.currentSnapshots.every(current)
  );
}

/** Strict seat-summary validator: no field is coerced or defaulted. */
function parseSeatSummaryFacts(value: unknown): value is SeatSummaryFacts {
  if (!object(value) || !("snapshot" in value) || !Array.isArray(value.rows))
    return false;
  const snapshot = (row: unknown): boolean =>
    object(row) &&
    text(row.snapshotId, 200) &&
    text(row.seatCoverage, 40) &&
    integer(row.seatSourceCount);
  const summaryRow = (row: unknown): boolean =>
    object(row) && text(row.intervalsJson, 65536) && text(row.snapshotId, 200);
  return (
    (value.snapshot === null || snapshot(value.snapshot)) &&
    value.rows.every(summaryRow)
  );
}

function configuration(): Config {
  const raw = process.env[ENV];
  if (!raw) return unavailable("LANE37_CONFIGURATION_REQUIRED");
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable("LANE37_CONFIGURATION_INVALID");
  }
  if (
    !object(value) ||
    !text(value.privateBaseUrl, 512) ||
    typeof value.timeoutMs !== "number" ||
    !Number.isSafeInteger(value.timeoutMs) ||
    value.timeoutMs < 250 ||
    value.timeoutMs > 30_000 ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  )
    return unavailable("LANE37_CONFIGURATION_INVALID");
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return unavailable("LANE37_CONFIGURATION_INVALID");
  }
  const port = Number(base.port);
  if (
    base.protocol !== "http:" ||
    !["127.0.0.1", "[::1]"].includes(base.hostname) ||
    !base.port ||
    RESERVED_PORTS.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    base.origin !== value.privateBaseUrl
  )
    return unavailable("LANE37_CONFIGURATION_INVALID");
  const holdings: Holding[] = [];
  for (const item of value.holdings) {
    if (
      !object(item) ||
      !text(item.origin, 512) ||
      !text(item.holdingId, 200) ||
      item.holdingId.length === 0 ||
      !slug(item.holdingSlug) ||
      !(item.companyId === undefined || text(item.companyId, 200))
    )
      return unavailable("LANE37_CONFIGURATION_INVALID");
    let origin: URL;
    try {
      origin = new URL(String(item.origin));
    } catch {
      return unavailable("LANE37_CONFIGURATION_INVALID");
    }
    if (origin.protocol !== "https:" || origin.origin !== item.origin || origin.username || origin.password)
      return unavailable("LANE37_CONFIGURATION_INVALID");
    holdings.push({
      origin: origin.origin,
      host: origin.host,
      holdingId: String(item.holdingId),
      holdingSlug: String(item.holdingSlug),
      ...(item.companyId === undefined ? {} : { companyId: String(item.companyId) }),
    });
  }
  return { base: base.origin, timeoutMs: value.timeoutMs, holdings };
}

function event(value: unknown): value is { eventId: number; capturedAt: number; present: boolean; stateJson: string | null } {
  return (
    object(value) &&
    integer(value.eventId) &&
    integer(value.capturedAt) &&
    typeof value.present === "boolean" &&
    stateJson(value.stateJson)
  );
}

function parseRows(value: unknown): value is SeatHistoryRows {
  if (
    !object(value) ||
    !(value.historyStartedAt === null || integer(value.historyStartedAt)) ||
    !Array.isArray(value.assignments) ||
    !Array.isArray(value.members) ||
    !Array.isArray(value.roles)
  )
    return false;
  if (
    !value.assignments.every(
      (row) =>
        object(row) &&
        text(row.assignmentId, 200) &&
        event(row),
    ) ||
    !value.members.every(
      (row) =>
        object(row) &&
        text(row.companyId, 200) &&
        text(row.userId, 200) &&
        event(row),
    ) ||
    !value.roles.every(
      (row) =>
        object(row) &&
        text(row.companyId, 200) &&
        text(row.roleId, 200) &&
        event(row),
    )
  )
    return false;
  return true;
}

function parseMeter(value: unknown): value is HoldingSeatMeter {
  if (!object(value) || !["measured", "unavailable"].includes(String(value.coverage)) || !Array.isArray(value.users))
    return false;
  return value.users.every(
    (user) =>
      object(user) &&
      text(user.userId, 200) &&
      Array.isArray(user.intervals) &&
      user.intervals.every(
        (interval) => Array.isArray(interval) && interval.length === 2 && interval.every((point) => integer(point)),
      ),
  );
}

/** Read the owner-owned seat history and derived Holding meter. No SQL is
 * emitted, accepted or executed here and there is no local fallback. */
export async function readNativeSeatHistory(
  actor: Lane37Actor,
  start: number,
  end: number,
  hasCutoffDependency: boolean,
): Promise<NativeSeatHistory> {
  if (
    !integer(start) ||
    !integer(end) ||
    start >= end ||
    typeof hasCutoffDependency !== "boolean"
  )
    return unavailable("LANE37_INPUT_INVALID");
  const cfg = configuration();
  const target = selectTarget(cfg, actor);
  const companyId = actor.companyId ?? target.companyId;
  if (companyId !== undefined && !text(companyId, 200)) return unavailable("LANE37_INPUT_INVALID");

  let response: Response;
  try {
    const url = new URL(
      `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/commercial/seat-history?start=${start}&end=${end}`,
      cfg.base,
    );
    response = await fetch(url, {
      method: "GET",
      headers: new Headers({
        host: target.host,
        origin: target.origin,
        accept: "application/json",
        "cache-control": "no-cache",
        "x-erpx-context-holding": target.holdingId,
        ...(companyId === undefined ? {} : { "x-erpx-context-company": companyId }),
        "x-erpx-lane37-cutoff-dependency": hasCutoffDependency ? "true" : "false",
      }),
      cache: "no-store",
      redirect: "error",
      signal: AbortSignal.timeout(cfg.timeoutMs),
    });
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  if (
    !object(payload) ||
    !parseRows(payload.rows) ||
    !parseMeter(payload.meter)
  )
    return unavailable("LANE37_RESPONSE_INVALID");
  return { rows: payload.rows, meter: payload.meter };
}

/** Read the owner-owned control-DB usage projection facts for one billing
 * month. The owner executes the three retired statement reads with sqlx; this bridge
 * emits no SQL and fails closed with 503 on any transport/validation failure. */
export async function readNativeProjectionFacts(
  actor: Lane37Actor,
  period: string,
): Promise<ProjectionFacts> {
  if (!month(period)) return unavailable("LANE37_INPUT_INVALID");
  const cfg = configuration();
  const target = selectTarget(cfg, actor);
  const companyId = actor.companyId ?? target.companyId;
  let response: Response;
  try {
    const url = new URL(
      `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/commercial/usage-projection-facts?month=${period}`,
      cfg.base,
    );
    response = await fetch(url, {
      method: "GET",
      headers: new Headers({
        host: target.host,
        origin: target.origin,
        accept: "application/json",
        "cache-control": "no-cache",
        "x-erpx-context-holding": target.holdingId,
        ...(companyId === undefined ? {} : { "x-erpx-context-company": companyId }),
      }),
      cache: "no-store",
      redirect: "error",
      signal: AbortSignal.timeout(cfg.timeoutMs),
    });
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  if (!parseProjectionFacts(payload)) return unavailable("LANE37_RESPONSE_INVALID");
  return payload;
}

/** Read the owner-owned control-DB seat summary for one billing month
 * (read-tail r2). The owner executes both retired statements in one unit;
 * this bridge emits no SQL, holds no caller transaction and fails closed
 * with 503 on any transport or validation failure. */
export async function readNativeSeatSummary(
  actor: Lane37Actor,
  period: string,
): Promise<SeatSummaryFacts> {
  if (!month(period)) return unavailable("LANE37_INPUT_INVALID");
  const cfg = configuration();
  const target = selectTarget(cfg, actor);
  const companyId = actor.companyId ?? target.companyId;
  let response: Response;
  try {
    const url = new URL(
      `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/commercial/seat-summary?month=${period}`,
      cfg.base,
    );
    response = await fetch(url, {
      method: "GET",
      headers: new Headers({
        host: target.host,
        origin: target.origin,
        accept: "application/json",
        "cache-control": "no-cache",
        "x-erpx-context-holding": target.holdingId,
        ...(companyId === undefined ? {} : { "x-erpx-context-company": companyId }),
      }),
      cache: "no-store",
      redirect: "error",
      signal: AbortSignal.timeout(cfg.timeoutMs),
    });
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  if (!parseSeatSummaryFacts(payload)) return unavailable("LANE37_RESPONSE_INVALID");
  return payload;
}


