import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";

export type DevNativeMigrationTarget = Readonly<{ database: string; environment: string | undefined }>;
export type DevNativeMigrationPlan = Readonly<{ kind: string; sql: string; values: readonly string[] }>;

const root = resolve(import.meta.dirname, "../..");
const devDb = /^erpx_dev_[a-z0-9_]+$/;
const nameOk = (value: string): boolean =>
  value.length <= 240 && !value.includes("..") && /^[A-Za-z0-9][A-Za-z0-9_.-]*\.sql$/.test(value);
const hexOk = (value: string): boolean => /^[0-9a-f]{64}$/.test(value);

function fail(code: string): never {
  throw new Error(code);
}

export function assertDevNativeMigrationTarget(target: DevNativeMigrationTarget): DevNativeMigrationTarget {
  if (!target || typeof target.database !== "string" || typeof target.environment !== "string")
    fail("DEV_NATIVE_MIGRATION_TARGET_REQUIRED");
  if (target.environment !== "local" && target.environment !== "development")
    fail("DEV_NATIVE_MIGRATION_DEVELOPMENT_ONLY");
  if (!devDb.test(target.database)) fail("DEV_NATIVE_MIGRATION_DATABASE_UNSUPPORTED");
  return Object.freeze({ database: target.database, environment: target.environment });
}

export function verifyDevNativeMigrationIdentity(
  observed: Readonly<{ database: string; identity: string }>,
  expected: Readonly<{ database: string; identity: string; environment: string | undefined }>,
): DevNativeMigrationTarget {
  const target = assertDevNativeMigrationTarget(expected);
  if (
    !observed ||
    typeof observed.identity !== "string" ||
    !devDb.test(observed.identity) ||
    observed.database !== expected.database ||
    observed.identity !== expected.identity
  )
    fail("DEV_NATIVE_MIGRATION_IDENTITY_MISMATCH");
  return target;
}

type Entry = Readonly<{ sql: string; arity: number }>;

const control: Readonly<Record<string, Entry>> = {
  runtime_rd_migration_receipts: { sql: "SELECT name FROM erpx_migration_receipts() ORDER BY name", arity: 0 },
  runtime_rd_receipt_table_present: { sql: "SELECT to_regclass('public.erpx_migrations') IS NOT NULL present", arity: 0 },
  runtime_rd_migration_checksum: { sql: "SELECT checksum FROM erpx_migrations WHERE name=$1", arity: 1 },
  runtime_rd_coverage_procedure_present: { sql: "SELECT to_regprocedure('ensure_work_cache_coverage()') IS NOT NULL present", arity: 0 },
  runtime_rd_coverage_refresh: { sql: "SELECT ensure_work_cache_coverage()", arity: 0 },
  runtime_rd_migration_lock: { sql: "SELECT pg_advisory_lock(714928001)", arity: 0 },
  runtime_rd_migration_unlock: { sql: "SELECT pg_advisory_unlock(714928001)", arity: 0 },
};

const createLedger: Entry = {
  sql: "CREATE TABLE IF NOT EXISTS erpx_migrations(name TEXT PRIMARY KEY,checksum TEXT NOT NULL,applied_at TIMESTAMPTZ NOT NULL DEFAULT now())",
  arity: 0,
};
const insertReceipt: Entry = { sql: "INSERT INTO erpx_migrations(name,checksum) VALUES($1,$2)", arity: 2 };

let cache: ReadonlyMap<string, Entry> | undefined;

function readSource(rel: string): string {
  try {
    return readFileSync(join(root, rel), "utf8");
  } catch {
    return fail(`DEV_NATIVE_MIGRATION_SOURCE_UNAVAILABLE:${rel}`);
  }
}

function need(ok: boolean, kind: string): void {
  if (!ok) fail(`DEV_NATIVE_MIGRATION_SOURCE_DRIFT:${kind}`);
}

function load(): ReadonlyMap<string, Entry> {
  if (cache) return cache;
  const cp = readSource("platform/runtime/server/src/adapters/postgres/control_plane.rs");
  const port = readSource("platform/runtime/server/src/adapters/control_plane_read_port.rs");
  const migRs = readSource("platform/runtime/server/src/adapters/postgres/migrations.rs");
  const nativeSql = readSource("platform/runtime/server/src/adapters/native_command_sql.rs");
  let contract: unknown;
  try {
    contract = JSON.parse(readSource("platform/runtime/server/src/runtime-migrations-sql.json")) as unknown;
  } catch {
    return fail("DEV_NATIVE_MIGRATION_SOURCE_INVALID:runtime-migrations-sql.json");
  }
  const keys = contract !== null && typeof contract === "object" && !Array.isArray(contract) ? Object.keys(contract) : [];
  need(keys.length === 1 && keys[0] === "migrations_insert", "runtime_migrations_insert");
  need((contract as Record<string, unknown>).migrations_insert === insertReceipt.sql, "runtime_migrations_insert");
  need(cp.includes("714_928_001"), "runtime_rd_migration_lock");
  const entries = new Map<string, Entry>(Object.entries(control));
  entries.set("runtime_migrations_ledger_create", createLedger);
  entries.set("runtime_migrations_insert", insertReceipt);
  for (const [kind, entry] of entries) {
    if (!kind.startsWith("runtime_rd_")) continue;
    need(port.includes(`"${kind}"`), kind);
    need(kind === "runtime_rd_coverage_refresh" ? port.includes(JSON.stringify(entry.sql)) : cp.includes(JSON.stringify(entry.sql)), kind);
    if (entry.arity === 1) need(entry.sql.includes("$1") && !entry.sql.includes("$2"), kind);
    if (entry.arity === 0) need(!entry.sql.includes("$"), kind);
  }
  need(migRs.includes(JSON.stringify(createLedger.sql)), "runtime_migrations_ledger_create");
  need(nativeSql.includes(JSON.stringify(insertReceipt.sql)), "runtime_migrations_insert");
  cache = entries;
  return entries;
}

export function listDevNativeMigrationKinds(target: DevNativeMigrationTarget): readonly string[] {
  assertDevNativeMigrationTarget(target);
  return Object.freeze([...load().keys()]);
}

function planEntry(
  kind: string,
  values: readonly unknown[] = [],
): DevNativeMigrationPlan {
  if (typeof kind !== "string" || kind === "") fail("DEV_NATIVE_MIGRATION_KIND_REQUIRED");
  const entry = load().get(kind);
  if (!entry) fail(`DEV_NATIVE_MIGRATION_KIND_UNKNOWN:${kind}`);
  if (!Array.isArray(values) || values.length !== entry.arity) fail(`DEV_NATIVE_MIGRATION_VALUES_ARITY:${kind}`);
  if (!values.every((value) => typeof value === "string")) fail(`DEV_NATIVE_MIGRATION_VALUES_INVALID:${kind}`);
  const binds = values as readonly string[];
  if (kind === "runtime_rd_migration_checksum" && !nameOk(binds[0]!)) fail("DEV_NATIVE_MIGRATION_NAME_INVALID");
  if (kind === "runtime_migrations_insert" && (!nameOk(binds[0]!) || !hexOk(binds[1]!)))
    fail("DEV_NATIVE_MIGRATION_RECEIPT_INVALID");
  return Object.freeze({ kind, sql: entry.sql, values: Object.freeze([...binds]) });
}

export function assertDevNativeMigrationLoopback(url: URL): void {
  if (
    !url ||
    typeof url.hostname !== "string" ||
    !["postgres:", "postgresql:"].includes(url.protocol) ||
    !["127.0.0.1", "localhost", "[::1]"].includes(url.hostname) ||
    url.search
  )
    fail("DEV_NATIVE_MIGRATION_CONNECTION_NOT_LOOPBACK");
}

export function planDevNativeMigration(
  kind: string,
  values: readonly unknown[] = [],
  target: DevNativeMigrationTarget,
): DevNativeMigrationPlan {
  assertDevNativeMigrationTarget(target);
  return planEntry(kind, values);
}

export function createDevNativeMigrationPlanner(
  target: DevNativeMigrationTarget,
): (kind: string, values?: readonly unknown[]) => Promise<DevNativeMigrationPlan> {
  const checked = assertDevNativeMigrationTarget(target);
  return async (kind: string, values: readonly unknown[] = []): Promise<DevNativeMigrationPlan> =>
    planDevNativeMigration(kind, values, checked);
}

export type SuiteNativeMigrationTarget = Readonly<{ database: string }>;

const suiteDb = /^erpx_test_[a-f0-9]{10}_(?:control(?:_read)?|h00[1-3](?:_read)?)_db$/;

export function assertSuiteNativeMigrationTarget(target: SuiteNativeMigrationTarget): SuiteNativeMigrationTarget {
  if (!target || typeof target.database !== "string" || !suiteDb.test(target.database))
    fail("SUITE_NATIVE_MIGRATION_DATABASE_UNSUPPORTED");
  return Object.freeze({ database: target.database });
}

export function planSuiteNativeMigration(
  kind: string,
  values: readonly unknown[] = [],
  target: SuiteNativeMigrationTarget,
): DevNativeMigrationPlan {
  assertSuiteNativeMigrationTarget(target);
  return planEntry(kind, values);
}

export function createSuiteNativeMigrationPlanner(
  target: SuiteNativeMigrationTarget,
): (kind: string, values?: readonly unknown[]) => Promise<DevNativeMigrationPlan> {
  const checked = assertSuiteNativeMigrationTarget(target);
  return async (kind: string, values: readonly unknown[] = []): Promise<DevNativeMigrationPlan> =>
    planSuiteNativeMigration(kind, values, checked);
}

if (import.meta.main) {
  const target = { database: "", environment: process.env.ERPX_ENVIRONMENT as string | undefined };
  let kind = "";
  let list = false;
  const binds: string[] = [];
  for (const arg of process.argv.slice(2)) {
    if (arg === "--list") list = true;
    else if (arg.startsWith("--database=")) target.database = arg.slice("--database=".length);
    else if (arg.startsWith("--kind=")) kind = arg.slice("--kind=".length);
    else if (arg.startsWith("--bind=")) binds.push(arg.slice("--bind=".length));
    else fail(`DEV_NATIVE_MIGRATION_OPTION_UNKNOWN:${arg}`);
  }
  const checked = assertDevNativeMigrationTarget(target);
  console.log(
    list
      ? JSON.stringify({ database: checked.database, kinds: listDevNativeMigrationKinds(checked) }, null, 2)
      : JSON.stringify(planDevNativeMigration(kind, binds, checked), null, 2),
  );
}
