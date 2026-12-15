import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { BillingView } from "@erpx/billing-ui/lib/billing";
import type { BillingInput } from "@erpx/billing-server/domain/billing";
import type { HoldingTargetBillingPeriodView } from "@erpx/billing-server/domain/target";

/**
 * Pure Billing owner transport. It carries the retained browser Host, cookie
 * and current context headers to the private native owner router and validates
 * the exact response before a page renders it. It never mints a session,
 * Holding, Platform role or command key.
 */
export type NativeBillingPageContext = {
  userId: string;
  holdingId: string;
  holdingSlug: string;
  platform: boolean;
  role: string;
  assignmentId: string;
  expiresAt?: number | null;
};

export type NativeBillingReadInput = Readonly<{
  holdingId: string;
  holdingSlug: string;
}>;

type NativeBillingConfiguration = Readonly<{
  privateBaseUrl: string;
  holdings: readonly Readonly<{
    origin: string;
    holdingSlug: string;
    holdingId: string;
  }>[];
  timeoutMs: number;
}>;

type NativeBillingTransport = (
  method: "GET" | "POST",
  url: URL,
  headers: Headers,
  body: string | undefined,
  signal: AbortSignal,
) => Promise<Response>;

type NativeBillingCommandInput = Readonly<{
  holdingId: string;
  holdingSlug: string;
  action: "cost" | "delete-cost" | "complete-costs" | "approve-target-rollout" | "verify-provider-cost" | "verify-statement" | "retry" | "record-operating-cost" | "review-target-capacity" | "approve-target-extra" | "rate-target" | "approve-target" | "enroll" | "change-plan" | "cancel-hosted" | "withdraw" | "revise-plan" | "assign-target" | "portal" | "setup" | "resolve-legacy" | "payment-mode";
  key: string;
  body: Readonly<Record<string, unknown>>;
}>;

/**
 * Exact retained-input to native-owner mapping for the Billing actions whose
 * native authority matches the retained contract. `cost`, `delete-cost` and
 * `complete-costs` use the owner `require_cost_command` gate, which requires
 * the same platform `platform_admin` actor. `retry`, `approve-target-rollout`
 * `verify-statement`, `verify-provider-cost`, `record-operating-cost` and
 * `review-target-capacity`, `approve-target-extra` and `rate-target` use `require_target_command`
 * (holding_owner): the Holding-host navigation
 * default sends a Platform reviewer to the target Holding host before dispatch,
 * preserving the retained authority.
 * `approve-target` is the platform-admin exception: its native gate is
 * `require_cost_command`, exactly the retained `adminActions` actor.
 * Composition mounts its router with a real Stripe customer port; no
 * fallback is added for the mounted route.
 * `enroll` is the Holding-owner counterpart of the already-native
 * `change-plan` / `cancel-hosted` / `withdraw` enrollment commands: its
 * native gate is `require_target_command`, exactly the retained
 * non-admin actor. Composition mounts its router with real Stripe
 * customer and legacy-subscription ports; no fallback is added for the
 * mounted route.
 * `change-plan`, `cancel-hosted` and `withdraw` now dispatch to that
 * same mounted enrollment router (`require_target_command`), and
 * `revise-plan` / `assign-target` dispatch to the mounted admin router
 * (`require_cost_command`, exactly the retained `adminActions` set).
 * `portal`, `setup`, `resolve-legacy` and `payment-mode` dispatch to
 * the native payment router (`require_payment_command`: a platform
 * administrator for any customer Holding, a Holding owner only for
 * their own — exactly the retained non-admin set). Composition mounts
 * that router with real Stripe customer and payment ports; an absent
 * transport fails closed at the caller, never on a TS writer.
 * `approve` / `void` keep their separate invoice command and return
 * `undefined` here.
 *
 * The owner request structs deny unknown fields, so this carries each accepted
 * field exactly once and never projects a subset.
 */
export function nativeBillingCommandRequest(
  input: BillingInput,
): { action: NativeBillingCommandInput["action"]; body: Record<string, unknown> } | undefined {
  const common = { version: input.version, reason: input.reason };
  switch (input.action) {
    case "cost":
      return {
        action: "cost",
        body: {
          ...common,
          periodId: input.periodId,
          ...(input.costId ? { costId: input.costId } : {}),
          category: input.category,
          amountSatang: input.amountSatang,
          serviceStart: input.serviceStart,
          serviceEnd: input.serviceEnd,
          note: input.note ?? "",
          simulated: input.simulated ?? false,
          evidenceId: input.evidenceId ?? null,
          ...(input.originalInvoiceId
            ? { originalInvoiceId: input.originalInvoiceId }
            : {}),
        },
      };
    case "delete-cost":
      return {
        action: "delete-cost",
        body: { ...common, costId: input.costId },
      };
    case "complete-costs":
      return {
        action: "complete-costs",
        body: {
          ...common,
          periodId: input.periodId,
          complete: input.complete ?? false,
        },
      };
    // The native retry body is exactly {jobId, reason} (deny_unknown_fields);
    // no optimistic version is carried into the owner command.
    case "retry":
      return { action: "retry", body: { jobId: input.jobId, reason: input.reason } };
    // ApproveBody is exactly {version, reason, targetMonth, minimumMarginBps}.
    case "approve-target-rollout":
      return {
        action: "approve-target-rollout",
        body: {
          ...common,
          targetMonth: input.targetMonth,
          minimumMarginBps: input.minimumMarginBps,
        },
      };
    // StatementBody is exactly {version, reason, targetMonth, provider,
    // statementId, originalCurrency, providerTotalMinor, evidenceId}.
    case "verify-statement":
      return {
        action: "verify-statement",
        body: {
          ...common,
          targetMonth: input.targetMonth,
          provider: input.provider,
          statementId: input.statementId,
          originalCurrency: input.originalCurrency,
          providerTotalMinor: input.providerTotalMinor,
          evidenceId: input.evidenceId,
        },
      };
    // ProviderCostBody is exactly {version, reason, targetMonth, sourceKey,
    // provider, statementId, originalCurrency, originalMinor, fxNumerator,
    // fxDenominator, providerCostSatang, evidenceId}.
    case "verify-provider-cost":
      return {
        action: "verify-provider-cost",
        body: {
          ...common,
          targetMonth: input.targetMonth,
          sourceKey: input.sourceKey,
          provider: input.provider,
          statementId: input.statementId,
          originalCurrency: input.originalCurrency,
          originalMinor: input.originalMinor,
          fxNumerator: input.fxNumerator,
          fxDenominator: input.fxDenominator,
          providerCostSatang: input.providerCostSatang,
          evidenceId: input.evidenceId,
        },
      };
    // OperatingCostBody is exactly {version, reason, targetMonth, category,
    // amountSatang, evidenceId}; the retained fields are renamed here.
    case "record-operating-cost":
      return {
        action: "record-operating-cost",
        body: {
          ...common,
          targetMonth: input.targetMonth,
          category: input.operatingCategory,
          amountSatang: input.operatingCostSatang,
          evidenceId: input.evidenceId,
        },
      };
    // CapacityBody is exactly {version, reason, targetMonth,
    // projectedOriginalBytes, primaryAvailableBytes, backupAvailableBytes,
    // reservedBytes, companyLimitBytes, evidenceId}.
    case "review-target-capacity":
      return {
        action: "review-target-capacity",
        body: {
          ...common,
          targetMonth: input.targetMonth,
          projectedOriginalBytes: input.projectedOriginalBytes,
          primaryAvailableBytes: input.primaryAvailableBytes,
          backupAvailableBytes: input.backupAvailableBytes,
          reservedBytes: input.reservedBytes,
          companyLimitBytes: input.companyLimitBytes,
          evidenceId: input.evidenceId,
        },
      };
    // ExtraBody is exactly {version, reason, targetMonth, extraKind,
    // amountSatang, serviceStart, serviceEnd, note, evidenceId}.
    case "approve-target-extra":
      return {
        action: "approve-target-extra",
        body: {
          ...common,
          targetMonth: input.targetMonth,
          extraKind: input.extraKind,
          amountSatang: input.amountSatang,
          serviceStart: input.serviceStart,
          serviceEnd: input.serviceEnd,
          note: input.note,
          evidenceId: input.evidenceId,
        },
      };
    // ApproveBody is exactly {version, reason, targetMonth}. An absent
    // targetMonth is dropped by JSON serialization and the native domain
    // answers TARGET_MONTH_REQUIRED, as the retained command did.
    case "approve-target":
      return {
        action: "approve-target",
        body: { ...common, targetMonth: input.targetMonth },
      };
    // RateBody is exactly {version, reason, targetMonth}.
    case "rate-target":
      return {
        action: "rate-target",
        body: { ...common, targetMonth: input.targetMonth },
      };
    // EnrollBody is exactly {version, reason, planId}. An absent planId
    // is dropped by JSON serialization and the native domain answers
    // PLAN_REQUIRED, as the retained command did.
    case "enroll":
      return {
        action: "enroll",
        body: { ...common, planId: input.planId },
      };
    // ChangePlanBody is exactly {version, reason, planId}. An absent
    // planId is dropped by JSON serialization and the native domain
    // answers PLAN_REQUIRED, as the retained command did.
    case "change-plan":
      return {
        action: "change-plan",
        body: { ...common, planId: input.planId },
      };
    // EnrollmentBody is exactly {version, reason} for both remaining
    // enrollment commands; no other retained field reaches the owner.
    case "cancel-hosted":
      return {
        action: "cancel-hosted",
        body: { ...common },
      };
    case "withdraw":
      return {
        action: "withdraw",
        body: { ...common },
      };
    // RevisePlanBody is exactly {version, reason, planId,
    // supportSatang, planRevision}. Absent optionals are dropped by
    // JSON serialization and the native domain answers PLAN_REQUIRED
    // or BILLING_REQUEST_INVALID, as the retained command did.
    case "revise-plan":
      return {
        action: "revise-plan",
        body: {
          ...common,
          planId: input.planId,
          supportSatang: input.supportSatang,
          planRevision: input.planRevision,
        },
      };
    // AssignTargetBody is exactly {version, reason, targetMonth,
    // targetMode, priceId}. Absent targetMonth/targetMode fields are
    // dropped by JSON serialization and the native ingress answers
    // BILLING_REQUEST_INVALID; an invalid month or mode reaches the
    // domain and answers TARGET_ASSIGNMENT_REQUIRED.
    case "assign-target":
      return {
        action: "assign-target",
        body: {
          ...common,
          targetMonth: input.targetMonth,
          targetMode: input.targetMode,
          priceId: input.priceId,
        },
      };
    // LinkBody is exactly {version, reason} for all three link
    // commands; the return URL is a composition-side fact.
    case "portal":
      return {
        action: "portal",
        body: { ...common },
      };
    case "setup":
      return {
        action: "setup",
        body: { ...common },
      };
    case "resolve-legacy":
      return {
        action: "resolve-legacy",
        body: { ...common },
      };
    // PaymentModeBody is exactly {version, reason, paymentMode?,
    // consent?}. Absent optionals are dropped by JSON serialization
    // and the native domain answers MODE_REQUIRED /
    // CONSENT_REQUIRED, as the retained command did.
    case "payment-mode":
      return {
        action: "payment-mode",
        body: {
          ...common,
          paymentMode: input.paymentMode,
          consent: input.consent,
        },
      };
    default:
      return undefined;
  }
}

type UnknownRow = Record<string, unknown>;
const failure = (code: string, status?: number, message?: string): never => {
  throw new NativeBillingError(code, status, message);
};
const record = (value: unknown): value is UnknownRow =>
  value !== null && typeof value === "object" && !Array.isArray(value);
const exact = (value: unknown, keys: readonly string[]): value is UnknownRow =>
  record(value) &&
  Object.keys(value).length === keys.length &&
  keys.every((key) => Object.hasOwn(value, key));
const text = (value: unknown, max = 4096): value is string =>
  typeof value === "string" &&
  value.length > 0 &&
  new TextEncoder().encode(value).length <= max &&
  !/[\u0000-\u001f\u007f]/.test(value);
const optionalText = (value: unknown, max = 4096) =>
  value === null || text(value, max);
const lineText = (value: unknown, max = 4096): value is string =>
  typeof value === "string" &&
  value.length > 0 &&
  new TextEncoder().encode(value).length <= max &&
  !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(value);
const identifier = (value: unknown): value is string =>
  text(value, 200);
const optionalIdentifier = (value: unknown) =>
  value === null || identifier(value);
const integer = (value: unknown, min = 0): value is number =>
  typeof value === "number" && Number.isSafeInteger(value) && value >= min;
const optionalInteger = (value: unknown, min = 0) =>
  value === null || integer(value, min);
const boolean = (value: unknown): value is boolean =>
  typeof value === "boolean";
const array = (value: unknown, max: number): value is unknown[] =>
  Array.isArray(value) && value.length <= max;
const rows = (value: unknown, max: number): value is UnknownRow[] =>
  array(value, max) && value.every(record);
const month = (value: unknown): value is string =>
  typeof value === "string" && /^\d{4}-(0[1-9]|1[0-2])$/.test(value);
// The retained Stripe session-link allow-list, byte-exact with the
// native domain judgement: an `https:` URL whose hostname (after any
// userinfo) is one of the two Stripe session hosts.
const stripeSessionUrl = (value: unknown): value is string => {
  if (typeof value !== "string" || /[\s\u0000-\u001f\u007f]/.test(value))
    return false;
  const rest = value.startsWith("https://") ? value.slice(8) : null;
  if (rest === null) return false;
  const authority = rest.split(/[/?#]/)[0] ?? "";
  const host = (authority.split("@").pop() ?? "").split(":")[0];
  return host === "checkout.stripe.com" || host === "billing.stripe.com";
};

const planId = (value: unknown): value is string =>
  typeof value === "string" &&
  ["infrastructure", "standard", "priority", "platform_usage"].includes(value);
const invoiceLines = (value: unknown): value is string => {
  if (typeof value !== "string" || new TextEncoder().encode(value).length > 4 * 1024 * 1024)
    return false;
  try {
    const parsed: unknown = JSON.parse(value);
    return Array.isArray(parsed) && parsed.length <= 4096;
  } catch {
    return false;
  }
};
const unique = <T>(values: readonly T[]) => new Set(values).size === values.length;

const ACCOUNT_KEYS = [
  "holding_id",
  "version",
  "customer_id",
  "payment_mode",
  "consent_at",
  "setup_state",
  "card_json",
] as const;
const ENROLLMENT_KEYS = [
  "id",
  "plan_id",
  "started_at",
  "ended_at",
  "pending_plan",
  "pending_end",
  "effective_at",
] as const;
const PLAN_KEYS = [
  "id",
  "revision",
  "name",
  "support_satang",
  "effective_month",
] as const;
const PERIOD_KEYS = [
  "id",
  "month",
  "start_at",
  "end_at",
  "plan_id",
  "plan_revision",
  "support_satang",
  "costs_complete",
  "closed_at",
] as const;
const COST_KEYS = [
  "id",
  "period_id",
  "category",
  "amount_satang",
  "service_start",
  "service_end",
  "note",
  "simulated",
  "evidence_id",
  "invoice_id",
  "original_invoice_id",
] as const;
const INVOICE_KEYS = [
  "id",
  "period_id",
  "kind",
  "status",
  "total_satang",
  "lines_json",
  "stripe_id",
  "hosted_url",
  "pdf_url",
  "due_at",
  "payment_state",
  "created_at",
  "original_invoice_id",
] as const;
const AUDIT_KEYS = ["id", "actor", "action", "reason", "created_at"] as const;
const JOB_KEYS = ["id", "state", "last_error"] as const;
const LEGACY_KEYS = ["status", "subscription_id"] as const;
const CONTEXT_KEYS = [
  "userId",
  "holdingId",
  "platform",
  "role",
  "assignmentId",
  "expiresAt",
] as const;
const WORKSPACE_KEYS = [
  "sandbox",
  "now",
  "account",
  "enrollment",
  "plans",
  "periods",
  "costs",
  "invoices",
  "audit",
  "jobs",
  "legacy",
] as const;
const TARGET_KEYS = [
  "holdingId",
  "month",
  "assignment",
  "price",
  "measuredEvidence",
  "completeness",
  "measuredSourceCount",
  "verification",
  "lines",
  "totalSatang",
  "invoice",
  "state",
] as const;
const TARGET_SNAPSHOT_KEYS = [
  "refreshedAt",
  "sourceCount",
  "seatSourceCount",
  "aiCoverage",
  "storageCoverage",
  "seatCoverage",
] as const;
const TARGET_AI_KEYS = [
  "requests",
  "inputTokens",
  "outputTokens",
  "platformSucceeded",
  "platformVerified",
  "platformPending",
  "byok",
  "failed",
  "simulation",
  "unknown",
] as const;
const TARGET_STORAGE_KEYS = [
  "originalCount",
  "activeBytesAtEnd",
  "byteMilliseconds",
  "coverage",
] as const;
const TARGET_SEATS_KEYS = [
  "distinctUsers",
  "activeSeatMilliseconds",
  "coverage",
  "activeNow",
] as const;
const TARGET_ACTIVE_NOW_KEYS = ["status", "count", "asOf"] as const;
const TARGET_EVIDENCE_KEYS = ["snapshot", "ai", "storage", "seats"] as const;
const TARGET_ASSIGNMENT_KEYS = [
  "effectiveMonth",
  "mode",
  "priceId",
  "serviceStartedAt",
] as const;
const TARGET_PRICE_KEYS = [
  "id",
  "effectiveMonth",
  "baseMonthlySatang",
  "includedOriginalBytes",
  "storageSatangPerGbMonth",
  "aiMarkupPercent",
  "seatTermsStatus",
  "includedSeats",
  "seatMonthlySatang",
  "storageAllowanceMode",
  "ratingEnabled",
] as const;
const TARGET_COMPLETENESS_KEYS = ["ready", "missing", "meterSnapshotId"] as const;
const TARGET_VERIFICATION_KEYS = ["required", "verified"] as const;
const TARGET_LINE_KEYS = [
  "kind",
  "description",
  "amountSatang",
  "measuredQuantity",
] as const;
const TARGET_INVOICE_KEYS = ["id", "totalSatang", "status", "stripeId"] as const;
const TARGET_LINE_KINDS = ["base", "storage", "ai", "extra", "seat"] as const;
const TARGET_STATES = ["unassigned", "held", "ready", "approved"] as const;
class NativeBillingError extends Error {
  readonly code: string;
  readonly status?: number;
  constructor(code: string, status?: number, message?: string) {
    super(message ?? "The native Billing request could not be completed.");
    this.name = "NativeBillingError";
    this.code = code;
    this.status = status;
  }
}

/**
 * The owner serializes `BillingActor::context` for every Billing router
 * response: exactly `{userId, holdingId, platform, role, assignmentId,
 * expiresAt}`. Any other key set is a protocol mismatch and fails closed.
 *
 * `expiresAt` is the owner session expiry in epoch milliseconds. A caller that
 * knows its own session expiry must present the exact value (equality). The
 * retained page/route contexts (`WorkContext`, `PlatformContext`) do not expose
 * the session expiry, so a caller without it requires a positive, still-future
 * owner value instead; the owner re-validates the session on every request, so
 * this only rejects a stale or malformed projection.
 */
function context(
  value: unknown,
  actor: NativeBillingPageContext,
  input: NativeBillingReadInput,
): UnknownRow {
  if (!exact(value, CONTEXT_KEYS)) return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (
    value.userId !== actor.userId ||
    value.holdingId !== input.holdingId ||
    value.holdingId !== actor.holdingId ||
    value.platform !== actor.platform ||
    value.role !== actor.role ||
    value.assignmentId !== actor.assignmentId ||
    !integer(value.expiresAt, 1)
  )
    return failure("NATIVE_BILLING_CONTEXT_CHANGED");
  if (actor.expiresAt !== undefined && actor.expiresAt !== null) {
    if (value.expiresAt !== actor.expiresAt)
      return failure("NATIVE_BILLING_CONTEXT_CHANGED");
  } else if (value.expiresAt <= Date.now()) {
    return failure("NATIVE_BILLING_CONTEXT_CHANGED");
  }
  return value;
}

function accountRow(value: unknown, holdingId: string): boolean {
  if (!exact(value, ACCOUNT_KEYS)) return false;
  return (
    value.holding_id === holdingId &&
    integer(value.version) &&
    optionalIdentifier(value.customer_id) &&
    (value.payment_mode === "manual" || value.payment_mode === "auto") &&
    optionalInteger(value.consent_at) &&
    optionalText(value.setup_state, 80) &&
    (value.card_json === null ||
      (typeof value.card_json === "string" &&
        new TextEncoder().encode(value.card_json).length <= 16 * 1024))
  );
}

function enrollmentRow(value: unknown): boolean {
  if (!exact(value, ENROLLMENT_KEYS)) return false;
  return (
    identifier(value.id) &&
    planId(value.plan_id) &&
    integer(value.started_at) &&
    optionalInteger(value.ended_at) &&
    (value.ended_at === null || value.ended_at >= value.started_at) &&
    (value.pending_plan === null || planId(value.pending_plan)) &&
    boolean(value.pending_end) &&
    optionalInteger(value.effective_at) &&
    !(value.pending_plan !== null && value.pending_end === true)
  );
}

function planRow(value: unknown): boolean {
  if (!exact(value, PLAN_KEYS)) return false;
  return (
    planId(value.id) &&
    integer(value.revision, 1) &&
    text(value.name, 160) &&
    integer(value.support_satang) &&
    value.support_satang <= 100_000_000 &&
    month(value.effective_month)
  );
}

function periodRow(value: unknown): boolean {
  if (!exact(value, PERIOD_KEYS)) return false;
  return (
    identifier(value.id) &&
    month(value.month) &&
    integer(value.start_at) &&
    integer(value.end_at) &&
    value.end_at > value.start_at &&
    planId(value.plan_id) &&
    integer(value.plan_revision, 1) &&
    integer(value.support_satang) &&
    boolean(value.costs_complete) &&
    optionalInteger(value.closed_at)
  );
}

function costRow(value: unknown): boolean {
  if (!exact(value, COST_KEYS)) return false;
  return (
    identifier(value.id) &&
    identifier(value.period_id) &&
    ["hosting", "storage", "provider_ai", "adjustment"].includes(
      String(value.category),
    ) &&
    typeof value.amount_satang === "number" &&
    Number.isSafeInteger(value.amount_satang) &&
    value.amount_satang >= -100_000_000 &&
    value.amount_satang <= 100_000_000 &&
    (value.category === "adjustment" || value.amount_satang >= 0) &&
    integer(value.service_start) &&
    integer(value.service_end) &&
    Number(value.service_end) > Number(value.service_start) &&
    lineText(value.note, 2000) &&
    boolean(value.simulated) &&
    optionalIdentifier(value.evidence_id) &&
    optionalIdentifier(value.invoice_id) &&
    optionalIdentifier(value.original_invoice_id)
  );
}

function invoiceRow(value: unknown): boolean {
  if (!exact(value, INVOICE_KEYS)) return false;
  return (
    identifier(value.id) &&
    identifier(value.period_id) &&
    (value.kind === "main" || value.kind === "adjustment") &&
    text(value.status, 40) &&
    integer(value.total_satang) &&
    invoiceLines(value.lines_json) &&
    optionalIdentifier(value.stripe_id) &&
    (value.hosted_url === null ||
      (typeof value.hosted_url === "string" &&
        new TextEncoder().encode(value.hosted_url).length <= 2048)) &&
    (value.pdf_url === null ||
      (typeof value.pdf_url === "string" &&
        new TextEncoder().encode(value.pdf_url).length <= 2048)) &&
    optionalInteger(value.due_at) &&
    optionalText(value.payment_state, 80) &&
    integer(value.created_at) &&
    optionalIdentifier(value.original_invoice_id)
  );
}

function auditRow(value: unknown): boolean {
  if (!exact(value, AUDIT_KEYS)) return false;
  return (
    identifier(value.id) &&
    text(value.actor, 200) &&
    text(value.action, 80) &&
    lineText(value.reason, 1000) &&
    integer(value.created_at)
  );
}

function jobRow(value: unknown): boolean {
  if (!exact(value, JOB_KEYS)) return false;
  return (
    identifier(value.id) &&
    text(value.state, 40) &&
    (value.last_error === null ||
      (typeof value.last_error === "string" &&
        new TextEncoder().encode(value.last_error).length <= 4000))
  );
}

function legacyRow(value: unknown): boolean {
  if (!exact(value, LEGACY_KEYS)) return false;
  return text(value.status, 80) && optionalIdentifier(value.subscription_id);
}

function descending(
  rows: readonly UnknownRow[],
  key: "month" | "created_at",
): boolean {
  for (let index = 1; index < rows.length; index += 1) {
    const previous = rows[index - 1]!;
    const current = rows[index]!;
    if (key === "month") {
      const left = String(previous.month);
      const right = String(current.month);
      if (left < right) return false;
      if (left === right && String(previous.id) < String(current.id)) return false;
      continue;
    }
    const left = Number(previous.created_at);
    const right = Number(current.created_at);
    if (left < right) return false;
    if (left === right && String(previous.id) < String(current.id)) return false;
  }
  return true;
}

function workspaceData(
  value: unknown,
  actor: NativeBillingPageContext,
  input: NativeBillingReadInput,
): BillingView {
  if (!exact(value, WORKSPACE_KEYS)) return failure("NATIVE_BILLING_RESPONSE_INVALID");
  const account = value.account;
  const enrollment = value.enrollment;
  const legacy = value.legacy;
  const plans = value.plans;
  const periods = value.periods;
  const costs = value.costs;
  const invoices = value.invoices;
  const audit = value.audit;
  const jobs = value.jobs;
  if (
    value.sandbox !== true ||
    !integer(value.now) ||
    (account !== null && !accountRow(account, input.holdingId)) ||
    (enrollment !== null && !enrollmentRow(enrollment)) ||
    !rows(plans, 500) ||
    !rows(periods, 500) ||
    !rows(costs, 500) ||
    !rows(invoices, 500) ||
    !rows(audit, 100) ||
    !rows(jobs, 500) ||
    (legacy !== null && !legacyRow(legacy))
  )
    return failure("NATIVE_BILLING_RESPONSE_INVALID");

  if (!plans.every(planRow)) return failure("NATIVE_BILLING_RESPONSE_INVALID");
  const planKeys = new Set<string>();
  for (const plan of plans) {
    const key = `${String(plan.id)}\u0000${String(plan.revision)}`;
    if (planKeys.has(key)) return failure("NATIVE_BILLING_RESPONSE_INVALID");
    planKeys.add(key);
  }
  const planRank = (id: unknown) =>
    id === "infrastructure" ? 0 : id === "standard" ? 1 : id === "priority" ? 2 : 3;
  for (let index = 1; index < plans.length; index += 1) {
    const previous = plans[index - 1]!;
    const current = plans[index]!;
    const left = planRank(previous.id);
    const right = planRank(current.id);
    if (left > right) return failure("NATIVE_BILLING_RESPONSE_INVALID");
    if (
      left === right &&
      Number(previous.revision) > 0 &&
      Number(previous.revision) < Number(current.revision)
    )
      return failure("NATIVE_BILLING_RESPONSE_INVALID");
  }

  if (!periods.every(periodRow)) return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!unique(periods.map((row) => String(row.id))))
    return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!descending(periods, "month")) return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (
    !periods.every(
      (period) =>
        period.plan_id === "platform_usage" ||
        plans.some(
          (plan) =>
            plan.id === period.plan_id &&
            plan.revision === period.plan_revision,
        ),
    )
  )
    return failure("NATIVE_BILLING_RESPONSE_INVALID");
  const periodIds = new Set(periods.map((row) => String(row.id)));

  if (!costs.every(costRow)) return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!unique(costs.map((row) => String(row.id))))
    return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!costs.every((row) => periodIds.has(String(row.period_id))))
    return failure("NATIVE_BILLING_RESPONSE_INVALID");

  if (!invoices.every(invoiceRow)) return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!unique(invoices.map((row) => String(row.id))))
    return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!invoices.every((row) => periodIds.has(String(row.period_id))))
    return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!descending(invoices, "created_at"))
    return failure("NATIVE_BILLING_RESPONSE_INVALID");

  if (!audit.every(auditRow)) return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!unique(audit.map((row) => String(row.id))))
    return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!descending(audit, "created_at"))
    return failure("NATIVE_BILLING_RESPONSE_INVALID");

  if (!jobs.every(jobRow)) return failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!unique(jobs.map((row) => String(row.id))))
    return failure("NATIVE_BILLING_RESPONSE_INVALID");

  if (
    actor.holdingId !== input.holdingId ||
    actor.holdingSlug !== input.holdingSlug ||
    (account !== null && accountRow(account, actor.holdingId) === false)
  )
    return failure("NATIVE_BILLING_CONTEXT_CHANGED");
  return value as BillingView;
}

const safeInteger = (value: unknown): value is number =>
  typeof value === "number" && Number.isSafeInteger(value);
const optionalSafeInteger = (value: unknown) =>
  value === null || safeInteger(value);

/**
 * Exact validator for the Rust Holding-owner narrowed target projection
 * (`holding_target_data`). Every level must carry exactly the owner keys;
 * the full Platform view fields (`approval`, `sources`,
 * `statementReconciliation`, `operatingCosts`, snapshot `id`, AI provider
 * costs and AI `sources`) are a protocol mismatch here and fail closed.
 */
function targetData(
  value: unknown,
  input: NativeBillingReadInput & { month: string },
): HoldingTargetBillingPeriodView {
  const invalid = () => failure("NATIVE_BILLING_RESPONSE_INVALID");
  if (!exact(value, TARGET_KEYS)) return invalid();
  if (value.holdingId !== input.holdingId)
    return failure("NATIVE_BILLING_CONTEXT_CHANGED");
  if (!month(value.month) || value.month !== input.month) return invalid();
  const assignment = value.assignment;
  if (
    assignment !== null &&
    (!exact(assignment, TARGET_ASSIGNMENT_KEYS) ||
      !month(assignment.effectiveMonth) ||
      (assignment.mode !== "shadow" && assignment.mode !== "sandbox_invoice") ||
      !identifier(assignment.priceId) ||
      !integer(assignment.serviceStartedAt))
  )
    return invalid();
  const price = value.price;
  if (
    price !== null &&
    (!exact(price, TARGET_PRICE_KEYS) ||
      !identifier(price.id) ||
      !month(price.effectiveMonth) ||
      !integer(price.baseMonthlySatang) ||
      !integer(price.includedOriginalBytes) ||
      !integer(price.storageSatangPerGbMonth) ||
      !integer(price.aiMarkupPercent) ||
      (price.seatTermsStatus !== "undefined" && price.seatTermsStatus !== "defined") ||
      !optionalInteger(price.includedSeats) ||
      !optionalInteger(price.seatMonthlySatang) ||
      (price.storageAllowanceMode !== "holding_flat" &&
        price.storageAllowanceMode !== "per_paid_seat_time") ||
      !boolean(price.ratingEnabled))
  )
    return invalid();
  const evidence = value.measuredEvidence;
  if (!exact(evidence, TARGET_EVIDENCE_KEYS)) return invalid();
  const snapshot = evidence.snapshot;
  if (
    snapshot !== null &&
    (!exact(snapshot, TARGET_SNAPSHOT_KEYS) ||
      !integer(snapshot.refreshedAt) ||
      !integer(snapshot.sourceCount) ||
      !integer(snapshot.seatSourceCount) ||
      (snapshot.aiCoverage !== "measured" && snapshot.aiCoverage !== "partial") ||
      (snapshot.storageCoverage !== "measured" &&
        snapshot.storageCoverage !== "partial") ||
      (snapshot.seatCoverage !== "measured" && snapshot.seatCoverage !== "unavailable"))
  )
    return invalid();
  const ai = evidence.ai;
  if (
    !exact(ai, TARGET_AI_KEYS) ||
    !optionalInteger(ai.requests) ||
    !optionalInteger(ai.inputTokens) ||
    !optionalInteger(ai.outputTokens) ||
    !integer(ai.platformSucceeded) ||
    !integer(ai.platformVerified) ||
    !integer(ai.platformPending) ||
    !integer(ai.byok) ||
    !integer(ai.failed) ||
    !integer(ai.simulation) ||
    !integer(ai.unknown)
  )
    return invalid();
  const storage = evidence.storage;
  if (
    !exact(storage, TARGET_STORAGE_KEYS) ||
    !optionalInteger(storage.originalCount) ||
    !optionalInteger(storage.activeBytesAtEnd) ||
    !optionalText(storage.byteMilliseconds, 100) ||
    (storage.coverage !== "measured" &&
      storage.coverage !== "partial" &&
      storage.coverage !== "unavailable")
  )
    return invalid();
  const seats = evidence.seats;
  if (
    !exact(seats, TARGET_SEATS_KEYS) ||
    !optionalInteger(seats.distinctUsers) ||
    !optionalText(seats.activeSeatMilliseconds, 100) ||
    (seats.coverage !== "measured" && seats.coverage !== "unavailable") ||
    !exact(seats.activeNow, TARGET_ACTIVE_NOW_KEYS) ||
    (seats.activeNow.status !== "measured" && seats.activeNow.status !== "unavailable") ||
    !optionalInteger(seats.activeNow.count) ||
    !optionalInteger(seats.activeNow.asOf)
  )
    return invalid();
  const completeness = value.completeness;
  if (
    !exact(completeness, TARGET_COMPLETENESS_KEYS) ||
    !boolean(completeness.ready) ||
    !array(completeness.missing, 500) ||
    !completeness.missing.every((reason) => text(reason, 200)) ||
    !optionalIdentifier(completeness.meterSnapshotId)
  )
    return invalid();
  if (!optionalInteger(value.measuredSourceCount)) return invalid();
  if (
    snapshot === null
      ? value.measuredSourceCount !== null
      : value.measuredSourceCount !== snapshot.sourceCount
  )
    return invalid();
  const verification = value.verification;
  if (
    !exact(verification, TARGET_VERIFICATION_KEYS) ||
    !integer(verification.required) ||
    !integer(verification.verified) ||
    verification.verified > verification.required
  )
    return invalid();
  const lines = value.lines;
  if (!rows(lines, 4096)) return invalid();
  for (const line of lines) {
    if (
      !exact(line, TARGET_LINE_KEYS) ||
      !(TARGET_LINE_KINDS as readonly string[]).includes(String(line.kind)) ||
      !lineText(line.description, 2000) ||
      !optionalSafeInteger(line.amountSatang) ||
      !optionalText(line.measuredQuantity, 2000)
    )
      return invalid();
  }
  if (!optionalSafeInteger(value.totalSatang)) return invalid();
  const invoice = value.invoice;
  if (
    invoice !== null &&
    (!exact(invoice, TARGET_INVOICE_KEYS) ||
      !identifier(invoice.id) ||
      !integer(invoice.totalSatang) ||
      !text(invoice.status, 40) ||
      !optionalIdentifier(invoice.stripeId))
  )
    return invalid();
  if (!(TARGET_STATES as readonly string[]).includes(String(value.state)))
    return invalid();
  return value as unknown as HoldingTargetBillingPeriodView;
}

function configuration(raw: NativeBillingConfiguration) {
  let base: URL;
  try {
    base = new URL(raw.privateBaseUrl);
  } catch {
    return failure("NATIVE_BILLING_CONFIGURATION_INVALID");
  }
  const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
  const port = Number(base.port);
  if (
    base.protocol !== "http:" ||
    !["127.0.0.1", "[::1]"].includes(base.hostname) ||
    !base.port ||
    reserved.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    raw.privateBaseUrl !== base.origin ||
    !integer(raw.timeoutMs, 250) ||
    raw.timeoutMs > 30000 ||
    !array(raw.holdings, 64) ||
    raw.holdings.length < 1
  )
    return failure("NATIVE_BILLING_CONFIGURATION_INVALID");
  const holdings = new Map<
    string,
    { host: string; origin: string; holdingSlug: string; holdingId: string }
  >();
  const holdingsById = new Map<
    string,
    { host: string; origin: string; holdingSlug: string; holdingId: string }
  >();
  for (const holding of raw.holdings) {
    let origin: URL;
    try {
      origin = new URL(holding.origin);
    } catch {
      return failure("NATIVE_BILLING_CONFIGURATION_INVALID");
    }
    if (
      origin.protocol !== "https:" ||
      holding.origin !== origin.origin ||
      origin.port ||
      origin.username ||
      origin.password ||
      !identifier(holding.holdingId) ||
      !/^[a-z0-9_-]{1,128}$/.test(holding.holdingSlug) ||
      holdings.has(origin.host) ||
      holdingsById.has(holding.holdingId)
    )
      return failure("NATIVE_BILLING_CONFIGURATION_INVALID");
    const entry = {
      host: origin.host,
      origin: holding.origin,
      holdingSlug: holding.holdingSlug,
      holdingId: holding.holdingId,
    };
    holdings.set(origin.host, entry);
    holdingsById.set(holding.holdingId, entry);
  }
  return { base, holdings, holdingsById, timeout: raw.timeoutMs };
}

function boundedHeader(
  incoming: Pick<Headers, "get">,
  name: string,
): string | undefined {
  const value = incoming.get(name);
  if (value === null) return undefined;
  if (
    value.length === 0 ||
    new TextEncoder().encode(value).length > 512 ||
    /[\u0000-\u001f\u007f]/.test(value)
  )
    return failure("NATIVE_BILLING_REQUEST_INVALID");
  return value;
}

/**
 * Resolve the private owner target for this call.
 *
 * * The retained Holding surface is Host-bound: the request Host selects the
 *   configured Holding and it must be exactly the requested target.
 * * A platform actor keeps the same requirement that the request comes from a
 *   configured Holding surface (the admin product runs inside a Holding host),
 *   but the target may be any configured Holding by immutable id. The owner
 *   re-authenticates the forwarded session and still requires a platform
 *   assignment (`require_cost_command`), so the cross-Holding target is a
 *   routing choice, never an authority grant.
 *
 * The ERPX management workspace keeps its own session audience. Its customer
 * Holding is a typed selector on the native Billing read rather than a Host.
 * Other Billing routes carry the resolved target Host/Origin.
 */
function ownerCall(
  transport: NativeBillingTransport,
  config: ReturnType<typeof configuration>,
  incoming: Pick<Headers, "get">,
  actor: NativeBillingPageContext,
  input: Pick<NativeBillingReadInput, "holdingId" | "holdingSlug">,
  method: "GET" | "POST",
  route: string,
  body: string | undefined,
  key: string | undefined,
  signal?: AbortSignal,
): Promise<Response> {
  const requestHost = incoming.get("host");
  const requesting = requestHost ? config.holdings.get(requestHost) : undefined;
  const holding = actor.platform
    ? config.holdingsById.get(input.holdingId)
    : requesting;
  if (
    !requestHost ||
    !requesting ||
    !holding ||
    holding.holdingSlug !== input.holdingSlug ||
    holding.holdingId !== input.holdingId ||
    actor.holdingSlug !== input.holdingSlug ||
    actor.holdingId !== input.holdingId
  )
    return Promise.reject(
      new NativeBillingError("NATIVE_BILLING_AUTHORITY_INVALID"),
    );
  const platformWorkspace = actor.platform && requesting.holdingId === "h003"
    && method === "GET" && route === "";
  const authority = platformWorkspace ? requesting : holding;
  const headers = new Headers({
    host: authority.host,
    accept: "application/json",
    "cache-control": "no-cache",
  });
  const cookie = incoming.get("cookie");
  if (cookie) {
    if (new TextEncoder().encode(cookie).length > 8192)
      return Promise.reject(new NativeBillingError("NATIVE_BILLING_COOKIE_LIMIT"));
    headers.set("cookie", cookie);
  }
  for (const name of [
    "x-erpx-platform-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-assignment-version",
  ]) {
    const value = boundedHeader(incoming, name);
    if (value !== undefined) headers.set(name, value);
  }
  if (platformWorkspace) {
    const selected = headers.get("x-erpx-platform-assignment");
    if (selected && selected !== actor.assignmentId)
      return Promise.reject(new NativeBillingError("NATIVE_BILLING_CONTEXT_CHANGED"));
    headers.set("x-erpx-platform-assignment", actor.assignmentId);
  }
  if (method === "POST") {
    if (!key || !/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
      return Promise.reject(new NativeBillingError("NATIVE_BILLING_REQUEST_INVALID"));
    const origin = incoming.get("origin");
    if (origin && origin !== requesting.origin)
      return Promise.reject(
        new NativeBillingError("ORIGIN_FORBIDDEN", 403, "Use the application origin."),
      );
    headers.set("content-type", "application/json");
    headers.set("idempotency-key", key);
    headers.set("origin", holding.origin);
  }
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(authority.holdingSlug)}/billing${route}`,
    config.base,
  );
  if (platformWorkspace) url.searchParams.set("holdingId", input.holdingId);
  const controller = new AbortController();
  const cancel = () => controller.abort();
  signal?.addEventListener("abort", cancel, { once: true });
  if (signal?.aborted) controller.abort();
  const timer = setTimeout(cancel, config.timeout);
  return transport(method, url, headers, body, controller.signal).finally(() => {
    clearTimeout(timer);
    signal?.removeEventListener("abort", cancel);
  });
}

function transportCall(
  transport: NativeBillingTransport,
  config: ReturnType<typeof configuration>,
  incoming: Pick<Headers, "get">,
  actor: NativeBillingPageContext,
  input: NativeBillingReadInput,
  signal?: AbortSignal,
): Promise<Response> {
  return ownerCall(transport, config, incoming, actor, input, "GET", "", undefined, undefined, signal);
}

async function boundedBytes(response: Response, limit: number): Promise<Uint8Array> {
  if (!response.body) return new Uint8Array();
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let bytes = 0;
  try {
    for (;;) {
      const next = await reader.read();
      if (next.done) break;
      bytes += next.value.byteLength;
      if (bytes > limit) {
        await reader.cancel();
        return failure("NATIVE_BILLING_RESPONSE_LIMIT");
      }
      chunks.push(next.value);
    }
  } finally {
    reader.releaseLock();
  }
  const data = new Uint8Array(bytes);
  let offset = 0;
  for (const chunk of chunks) {
    data.set(chunk, offset);
    offset += chunk.length;
  }
  return data;
}

async function boundedJson(response: Response): Promise<unknown> {
  if (response.redirected) {
    void response.body?.cancel().catch(() => undefined);
    return failure("NATIVE_BILLING_UNAVAILABLE", response.status);
  }
  const contentType = response.headers.get("content-type")?.split(";")[0]?.trim();
  if (response.status !== 200) {
    const body = await boundedBytes(response, 64 * 1024);
    let code: string | undefined;
    let message: string | undefined;
    if (contentType === "application/json") {
      try {
        const value: unknown = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(body));
        if (record(value) && record(value.error)) {
          if (text(value.error.code, 200)) code = value.error.code;
          if (text(value.error.message, 2000)) message = value.error.message;
        }
      } catch {
        // A malformed owner error keeps the bounded transport failure.
      }
    }
    return failure(code ?? "NATIVE_BILLING_UNAVAILABLE", response.status, message);
  }
  if (contentType !== "application/json") {
    void response.body?.cancel().catch(() => undefined);
    return failure("NATIVE_BILLING_RESPONSE_INVALID");
  }
  const data = await boundedBytes(response, 2 * 1024 * 1024);
  try {
    return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(data));
  } catch {
    return failure("NATIVE_BILLING_RESPONSE_INVALID");
  }
}

export function nativeBillingAvailable(): boolean {
  return process.env.ERPX_NATIVE_BILLING_CONFIG !== undefined;
}

export function nativeBillingConfiguration(raw: string): NativeBillingConfiguration {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw new NativeBillingError("NATIVE_BILLING_CONFIGURATION_INVALID");
  }
  if (
    !record(value) ||
    !text(value.privateBaseUrl) ||
    !integer(value.timeoutMs) ||
    !Array.isArray(value.holdings) ||
    !value.holdings.every(
      (holding: unknown) =>
        record(holding) &&
        text(holding.origin) &&
        text(holding.holdingSlug) &&
        text(holding.holdingId),
    )
  )
    return failure("NATIVE_BILLING_CONFIGURATION_INVALID");
  return value as unknown as NativeBillingConfiguration;
}

const directTransport: NativeBillingTransport = (
  method,
  url,
  headers,
  body,
  signal,
) => nativeRequest(url, {
  method,
  headers: Object.fromEntries(headers),
  body: body ?? undefined,
  signal,
}, 30_000);

export function createNativeBillingClient(
  raw: NativeBillingConfiguration,
  transport: NativeBillingTransport = directTransport,
) {
  const config = configuration(raw);
  const billing = async (
    incoming: Pick<Headers, "get">,
    actor: NativeBillingPageContext,
    input: NativeBillingReadInput,
    signal?: AbortSignal,
  ): Promise<BillingView> => {
    if (!identifier(input.holdingId) || !/^[a-z0-9_-]{1,128}$/.test(input.holdingSlug))
      return failure("NATIVE_BILLING_REQUEST_INVALID");
    const response = await transportCall(
      transport,
      config,
      incoming,
      actor,
      input,
      signal,
    ).catch((error: unknown) => {
      if (error instanceof NativeBillingError) throw error;
      return failure("NATIVE_BILLING_UNAVAILABLE");
    });
    const value = await boundedJson(response);
    if (!exact(value, ["data", "context"]))
      return failure("NATIVE_BILLING_RESPONSE_INVALID");
    context(value.context, actor, input);
    return workspaceData(value.data, actor, input);
  };
  const command = async (
    incoming: Pick<Headers, "get">,
    actor: NativeBillingPageContext,
    input: NativeBillingCommandInput,
    signal?: AbortSignal,
  ): Promise<{ ok: true; url?: string }> => {
    const route =
      input.action === "cost"
        ? "/costs/record"
        : input.action === "delete-cost"
          ? "/costs/delete"
          : input.action === "complete-costs"
            ? "/costs/complete"
            : input.action === "approve-target-rollout"
              ? "/target/rollout/approve"
              : input.action === "verify-provider-cost"
                ? "/target/provider/cost"
                : input.action === "verify-statement"
                  ? "/target/provider/statement"
                  : input.action === "retry"
                    ? "/jobs/retry"
                    : input.action === "record-operating-cost"
                      ? "/target/evidence/operating-cost"
                      : input.action === "review-target-capacity"
                        ? "/target/evidence/capacity"
                        : input.action === "approve-target-extra"
                          ? "/target/extra"
                          : input.action === "approve-target"
                            ? "/target/approve"
                            : input.action === "enroll"
                              ? "/hosted/enroll"
                              : input.action === "change-plan"
                                ? "/plans/change"
                                : input.action === "cancel-hosted"
                                  ? "/hosted/cancel"
                                  : input.action === "withdraw"
                                    ? "/hosted/withdraw"
                                    : input.action === "revise-plan"
                                      ? "/plans/revise"
                                      : input.action === "assign-target"
                                        ? "/target/assign"
                                        : input.action === "portal"
                                          ? "/stripe/portal"
                                          : input.action === "setup"
                                            ? "/stripe/setup"
                                            : input.action === "resolve-legacy"
                                              ? "/stripe/resolve-legacy"
                                              : input.action === "payment-mode"
                                                ? "/payment-mode"
                                                : "/target/rate";
    const response = await ownerCall(
      transport,
      config,
      incoming,
      actor,
      input,
      "POST",
      route,
      JSON.stringify(input.body),
      input.key,
      signal,
    ).catch((error: unknown) => {
      if (error instanceof NativeBillingError) throw error;
      return failure("NATIVE_BILLING_UNAVAILABLE");
    });
    const value = await boundedJson(response);
    if (!exact(value, ["data", "context"]))
      return failure("NATIVE_BILLING_RESPONSE_INVALID");
    context(value.context, actor, input);
    // Only the payment link commands may carry a `url`; every other
    // command receipt is exactly `{ok:true}`. A present link must pass
    // the retained Stripe session-host allow-list.
    if (
      !record(value.data) ||
      value.data.ok !== true ||
      !Object.keys(value.data).every((key) => key === "ok" || key === "url")
    )
      return failure("NATIVE_BILLING_RESPONSE_INVALID");
    if (!Object.hasOwn(value.data, "url")) return { ok: true };
    if (!stripeSessionUrl(value.data.url))
      return failure("NATIVE_BILLING_RESPONSE_INVALID");
    return { ok: true, url: value.data.url };
  };

  const invoice = async (
    incoming: Pick<Headers, "get">,
    actor: NativeBillingPageContext,
    input: NativeBillingReadInput & { route: string; key: string; body: unknown },
    signal?: AbortSignal,
  ) => {
    const response = await ownerCall(
      transport,
      config,
      incoming,
      actor,
      input,
      "POST",
      `/invoices${input.route}`,
      JSON.stringify(input.body),
      input.key,
      signal,
    ).catch((error: unknown) => {
      if (error instanceof NativeBillingError) throw error;
      return failure("NATIVE_BILLING_UNAVAILABLE");
    });
    const value = await boundedJson(response);
    if (!exact(value, ["data", "context"]))
      return failure("NATIVE_BILLING_RESPONSE_INVALID");
    context(value.context, actor, input);
    if (!exact(value.data, ["ok"]) || value.data.ok !== true)
      return failure("NATIVE_BILLING_RESPONSE_INVALID");
    return { ok: true };
  };

  const target = async (
    incoming: Pick<Headers, "get">,
    actor: NativeBillingPageContext,
    input: NativeBillingReadInput & { month: string },
    signal?: AbortSignal,
  ): Promise<HoldingTargetBillingPeriodView> => {
    if (
      !identifier(input.holdingId) ||
      !/^[a-z0-9_-]{1,128}$/.test(input.holdingSlug) ||
      !month(input.month)
    )
      return failure("NATIVE_BILLING_REQUEST_INVALID");
    const response = await ownerCall(
      transport,
      config,
      incoming,
      actor,
      input,
      "GET",
      `/target?month=${input.month}`,
      undefined,
      undefined,
      signal,
    ).catch((error: unknown) => {
      if (error instanceof NativeBillingError) throw error;
      return failure("NATIVE_BILLING_UNAVAILABLE");
    });
    const value = await boundedJson(response);
    if (!exact(value, ["data", "context"]))
      return failure("NATIVE_BILLING_RESPONSE_INVALID");
    context(value.context, actor, input);
    return targetData(value.data, input);
  };

  const holding = (holdingId: string) => {
    return [...config.holdings.values()].find(
      (candidate) => candidate.holdingId === holdingId,
    );
  };
  return { billing, command, invoice, target, holding };
}

/** Bounded failure policy for the retained page/route error handling. */
export function nativeBillingFailure(
  error: unknown,
): { status: number; code: string; message: string } | undefined {
  if (!(error instanceof NativeBillingError)) return undefined;
  if (error.code === "NATIVE_BILLING_CONTEXT_CHANGED")
    return {
      status: 409,
      code: "WORK_CONTEXT_CHANGED",
      message: "Your work role changed. Reload and review before retrying.",
    };
  if (error.status === 401)
    return { status: 401, code: "UNAUTHENTICATED", message: "Sign in to continue." };
  if (error.status === 403)
    return {
      status: 403,
      code: error.code === "NATIVE_BILLING_UNAVAILABLE" ? "FORBIDDEN" : error.code,
      message: error.message,
    };
  if (error.status === 404) return { status: 404, code: "NOT_FOUND", message: "Not found." };
  if (error.status === 409)
    return { status: 409, code: error.code, message: error.message };
  if (error.status === 422)
    return { status: 422, code: error.code, message: error.message };
  return {
    status: 503,
    code: "NATIVE_BILLING_UNAVAILABLE",
    message: "The native Billing projection is temporarily unavailable.",
  };
}
