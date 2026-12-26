import "server-only";
import { headers } from "next/headers";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeConfiguration, nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { executeNativeQuery, nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import type { SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import type { QueryResult } from "pg";

/**
 * Native Billing owner-write transport. Every remaining owner SQL literal is
 * owned by the Rust crate and selected by an allow-listed `kind`; this client
 * only carries the kind, positional values and bounded transport facts. The
 * caller binds and executes the returned statement in its own transaction,
 * together with its receipt/audit/outbox effects. A missing or malformed owner
 * response fails closed - there is no TypeScript SQL fallback or mirror.
 *
 * The owner route matches an exact registered Holding target from Host/Origin,
 * so callers need only send kind + values; the target Holding is routing, while
 * the real holding id is carried inside the owner-authored SQL values. Fixed
 * caller-unit commands (transaction boundaries and the plan advisory lock) are
 * owner kinds with an empty values array.
 */
type BillingOwnerStatement = Readonly<{ sql: string; values: unknown[] }>;

type Holding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  host: string;
}>;
type Settings = Readonly<{
  privateBaseUrl: string;
  holdings: readonly Holding[];
  timeoutMs: number;
}>;

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_BILLING_CONFIG;
  if (raw === undefined)
    throw new ApiError(
      503,
      "NATIVE_BILLING_UNAVAILABLE",
      "The native Billing owner service is not configured.",
    );
  return nativeConfiguration(
    raw,
    () => {
      throw new ApiError(
        503,
        "NATIVE_BILLING_CONFIGURATION_INVALID",
        "Billing owner transport is misconfigured.",
      );
    },
    { companyRequired: false, strictId: true },
  );
}

async function incoming(): Promise<Headers | undefined> {
  try {
    return await headers();
  } catch {
    return undefined;
  }
}

/** Fetch the owner-authored statement for one typed Billing write. */
export async function nativeBillingOwnerStatement(
  kind: string,
  values: readonly unknown[],
  now: number = Date.now(),
): Promise<BillingOwnerStatement> {
  const config = configuration();
  const request = await incoming();
  const requestHost = request?.get("host");
  let target = config.holdings.find(
    (holding) => holding.host === requestHost,
  );
  if (!target) {
    const matched = config.holdings.filter((holding) =>
      values.includes(holding.holdingId),
    );
    if (new Set(matched.map((holding) => holding.holdingId)).size > 1)
      throw new ApiError(
        503,
        "NATIVE_BILLING_UNAVAILABLE",
        "The native Billing owner service is unavailable.",
      );
    target = matched[0] ?? config.holdings[0];
  }
  if (!target)
    throw new ApiError(
      503,
      "NATIVE_BILLING_UNAVAILABLE",
      "The native Billing owner service is unavailable.",
    );
  const sent = new Headers({
    host: target.host,
    origin: target.origin,
    "content-type": "application/json",
    "idempotency-key": `billing:owner:${kind}:${now}`,
  });
  const cookie = request?.get("cookie");
  if (cookie) {
    sent.set("cookie", cookie);
    for (const name of [
      "x-erpx-platform-assignment",
      "x-erpx-context-revision",
      "x-erpx-context-company",
      "x-erpx-context-assignment",
      "x-erpx-context-assignment-version",
    ]) {
      const value = request?.get(name);
      if (value !== null && value !== undefined) sent.set(name, value);
    }
  } else {
    const secret = process.env.ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET;
    if (!secret)
      throw new ApiError(
        503,
        "NATIVE_BILLING_UNAVAILABLE",
        "The native Billing owner service is unavailable.",
      );
    sent.set("x-erpx-owner-write-system", secret);
  }
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(
        `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/billing/owner-write`,
        config.privateBaseUrl,
      ),
      {
        method: "POST",
        headers: Object.fromEntries(sent.entries()),
        body: JSON.stringify({ kind, values, now }),
      },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(
      503,
      "NATIVE_BILLING_UNAVAILABLE",
      "The native Billing owner service is unavailable.",
    );
  }
  const payload = (await response.json().catch(() => null)) as {
    data?: BillingOwnerStatement;
    error?: { code?: string; message?: string };
  } | null;
  if (response.status >= 300 && response.status < 400)
    throw new ApiError(
      503,
      "NATIVE_BILLING_UNAVAILABLE",
      "The native Billing owner service is unavailable.",
    );
  if (!response.ok || !payload?.data)
    throw new ApiError(
      response.ok ? 503 : response.status,
      payload?.error?.code ?? "NATIVE_BILLING_OWNER_WRITE_FAILED",
      payload?.error?.message ?? "The native Billing owner write failed.",
    );
  const statement = payload.data;
  if (
    typeof statement.sql !== "string" ||
    statement.sql.length === 0 ||
    !Array.isArray(statement.values)
  )
    throw new ApiError(
      503,
      "NATIVE_BILLING_RESPONSE_INVALID",
      "The native Billing owner statement was invalid.",
    );
  return { sql: statement.sql, values: statement.values };
}

/** pg PoolClient-style caller: fetch the owner SQL, execute in the caller's unit. */
export async function nativeBillingOwnerQuery(
  client: { query: (sql: string, values: readonly unknown[]) => Promise<QueryResult> },
  kind: string,
  values: readonly unknown[],
  now: number = Date.now(),
): Promise<QueryResult> {
  const statement = await nativeBillingOwnerStatement(kind, values, now);
  return executeNativeQuery<QueryResult>(client, statement);
}

/** SqlDatabase-style caller: fetch the owner SQL and bind it to a statement. */
export async function nativeBillingOwnerBind(
  db: import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase,
  kind: string,
  values: readonly unknown[],
  now: number = Date.now(),
): Promise<SqlStatement> {
  const statement = await nativeBillingOwnerStatement(kind, values, now);
  return nativeStatement(db, statement);
}
