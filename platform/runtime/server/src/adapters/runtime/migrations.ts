import { runtimeResourcePath } from "@erpx/platform-runtime-server/adapters/runtime/resources";
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { PostgresDatabase } from "@erpx/platform-runtime-server/adapters/runtime/postgres";
import type { PoolClient } from 'pg';
import { planRuntimeControlPlane } from '../native-runtime-control-plane';

export type MigrationPlanner = (kind: string, values?: readonly unknown[]) => Promise<{ sql: string; values: readonly unknown[] }>;

const nativeMigrationPlanner: MigrationPlanner = (kind, values) => planRuntimeControlPlane(kind, values ?? []);

/** Lock on the caller's own connection; the owner plans the fixed-key SQL. */
async function migrationLock(client: PoolClient, planner: MigrationPlanner) {
  const plan = await planner('runtime_rd_migration_lock');
  await client.query(plan.sql, [...plan.values]);
}
async function migrationUnlock(client: PoolClient, planner: MigrationPlanner) {
  const plan = await planner('runtime_rd_migration_unlock');
  await client.query(plan.sql, [...plan.values]);
}

// The receipt insert is owned by the Rust crate (runtime_stmt_22) and mirrored
// by runtime-migrations-sql.json; the test in native_command_sql.rs keeps the
// two identical. It must run on the caller's connection inside the same
// transaction as the DDL, not over the HTTP command ingress: the ingress may
// point at a different database that has no ledger tables.
const { migrations_insert: migrationReceiptSql } = JSON.parse(
  readFileSync(join(dirname(fileURLToPath(import.meta.url)), '../../runtime-migrations-sql.json'), 'utf8'),
) as { migrations_insert: string };

export type MigrationStatus = {
  track: 'control' | 'control-read' | 'holding-write' | 'holding-read';
  applied: number;
  pending: string[];
  latestApplied: string | null;
};

/** Read migration receipts without changing the database. */
export async function inspectMigrations(
  db: PostgresDatabase,
  track: MigrationStatus['track'],
  root = runtimeResourcePath('migrations/postgres'),
  planner: MigrationPlanner = nativeMigrationPlanner,
): Promise<MigrationStatus> {
  const files = (await readdir(join(root, track))).filter(file => file.endsWith('.sql')).sort();
  let names: string[] = [];
  try {
    // Application roles are deliberately denied direct access to the migration
    // receipt table. The migration-owned, read-only function exposes only the
    // receipt names needed by the operational screen while preserving that
    // boundary.
    const plan = await planner('runtime_rd_migration_receipts');
    names = (await db.prepare(plan.sql).bind(...plan.values).all<{ name: string }>()).results.map(row => row.name);
  } catch (error) {
    if (!['42P01', '42883'].includes((error as { code?: string }).code ?? '')) throw error;
    // A missing function does not prove that no migrations were applied.
    // Older Control tracks have receipts without the narrow read-only reader.
    // Inspect catalogue presence without falling back to privileged table reads.
    const plan = await planner('runtime_rd_receipt_table_present');
    const receiptTable = await db.prepare(plan.sql).bind(...plan.values).first<boolean>('present');
    if (receiptTable) throw Object.assign(new Error('MIGRATION_RECEIPTS_UNAVAILABLE'), {
      code: 'MIGRATION_RECEIPTS_UNAVAILABLE', cause: error,
    });
  }
  const appliedNames = new Set(names);
  return {
    track,
    applied: names.length,
    pending: files.filter(file => !appliedNames.has(file)),
    latestApplied: names.at(-1) ?? null,
  };
}

async function refreshCoverage(client: PoolClient, track: string, planner: MigrationPlanner) {
  if (track !== 'holding-write') return;
  const probe = await planner('runtime_rd_coverage_procedure_present');
  if (!(await client.query(probe.sql, [...probe.values])).rows[0].present) return;
  const refresh = await planner('runtime_rd_coverage_refresh');
  await client.query(refresh.sql, [...refresh.values]);
}

/** Schema clones still need the migration engine's repair for newly created tables. */
export async function refreshMigrationCoverage(db: PostgresDatabase, track: string, planner: MigrationPlanner = nativeMigrationPlanner) {
  if (!['control','control-read','holding-write','holding-read'].includes(track)) throw new Error('INVALID_MIGRATION_TRACK');
  const client = await db.pool.connect();
  try {
    await migrationLock(client, planner);
    await refreshCoverage(client, track, planner);
  } finally { await migrationUnlock(client, planner).catch(() => {}); client.release(); }
}

export async function migrateDatabase(db: PostgresDatabase, track: string, root = runtimeResourcePath('migrations/postgres'), planner: MigrationPlanner = nativeMigrationPlanner) {
  if (!['control','control-read','holding-write','holding-read'].includes(track)) throw new Error('INVALID_MIGRATION_TRACK');
  const client = await db.pool.connect();
  try {
    await migrationLock(client, planner);
    await client.query('CREATE TABLE IF NOT EXISTS erpx_migrations(name TEXT PRIMARY KEY,checksum TEXT NOT NULL,applied_at TIMESTAMPTZ NOT NULL DEFAULT now())');
    for (const name of (await readdir(join(root, track))).filter(f => f.endsWith('.sql')).sort()) {
      const sql = await readFile(join(root, track, name), 'utf8'), checksum = createHash('sha256').update(sql).digest('hex');
      const checksumPlan = await planner('runtime_rd_migration_checksum', [name]);
      const previous = await client.query(checksumPlan.sql, [...checksumPlan.values]);
      if (previous.rows.length) {
        // Two shipped 0041 variants exist in development. Preserve the original receipt;
        // 0042 repairs entitlement provenance additively and 0043 normalizes approval kinds.
        // This exception is pinned to both exact hashes, never to a filename alone.
        const repairedLeavePredecessor = track === 'holding-write' && name === '0041_leave_self_service.sql'
          && previous.rows[0].checksum === 'fb926c55f087b296c11f0f3356a32c2473bd3c56ea13834f25f186564da9038a'
          && checksum === '0b964e468801e0d410cbcce5e1b8f5d3c4cc85d095d51ec38feaa0d6844e007e';
        // A development-only 0293 receipt included one additional trailing
        // newline. Pin both exact hashes so the canonical SQL can proceed
        // without rewriting an applied migration receipt.
        const canonicalizedExecutiveEvidence = track === 'holding-write' && name === '0293_executive_evidence.sql'
          && previous.rows[0].checksum === '250b2bbc409499b500d4dfc3b667c3e9bd849a15d04749cf3047c804563790e9'
          && checksum === 'd713f4a01ef10cee409bc5a6cc40471154691a4d98903539cc698bf0bfd3964b';
        if (previous.rows[0].checksum !== checksum && !repairedLeavePredecessor && !canonicalizedExecutiveEvidence) throw new Error(`MIGRATION_CHANGED:${track}:${name}`);
        continue;
      }
      await client.query('BEGIN');
      try { await client.query(sql); await client.query(migrationReceiptSql, [name, checksum]); await client.query('COMMIT'); }
      catch (error) { await client.query('ROLLBACK'); throw error; }
    }
    await refreshCoverage(client, track, planner);
  } finally { await migrationUnlock(client, planner).catch(() => {}); client.release(); }
}
