import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const readRegistry = new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url);
const writeRegistry = new URL('../../../modules/talent/server/src/adapters/native_talent_write_sql.rs', import.meta.url);
const httpRegistry = new URL('../../../modules/talent/server/src/adapters/talent_http.rs', import.meta.url);
const readTransport = new URL('../../../modules/talent/server/src/adapters/native-talent-read.ts', import.meta.url);
const execTransport = new URL('../../../modules/talent/server/src/adapters/native-talent-exec.ts', import.meta.url);
const detailPage = new URL('../../../modules/talent/server/src/public/native-talent-detail-page.ts', import.meta.url);
const privacyFacade = new URL('../../../modules/talent/server/src/public/candidate-privacy-workspace.ts', import.meta.url);
const srcDir = new URL('../../../modules/talent/server/src/', import.meta.url);
const handoffs = new URL('../../../modules/people-payroll/server/src/adapters/people-handoffs.ts', import.meta.url);

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

// OCW960 zero-residual pin for retire.talent.read-tail-r30: the round sits
// between r29 (BEFORE=50) and r31 (BEFORE=49, after=48) in the historical
// sequence and was blocked with evidence in Nov 2026. Later native rounds
// cut the remaining family over, so at this HEAD no TS statement of any
// kind may remain in the talent owner and every kind a retained TS facade
// names must resolve in the Rust registries.
describe('talent read-tail r30 zero-residual reconciliation', () => {
  it('lowers the talent owner SELECT KPI strictly below the 49 r31 baseline to 0', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(49);
  });

  it('carries no TS SQL token of any statement kind', async () => {
    const sqlToken = /\bSELECT\b|\bINSERT\s+INTO\b|\bUPDATE\s+\w+\s+SET\b|\bDELETE\s+FROM\b|\bTRUNCATE\b|\bLOCK\s+TABLE\b|\bFOR\s+(?:UPDATE|SHARE)\b|pg_advisory_xact_lock/i;
    for (const f of await tsFiles(srcDir)) expect(await readFile(f, 'utf8'), f).not.toMatch(sqlToken);
  });

  it('registers every TS talent kind in the native Rust registries', async () => {
    const rust = `${await readFile(readRegistry, 'utf8')}\n${await readFile(writeRegistry, 'utf8')}`;
    const kinds = new Set<string>();
    for (const f of await tsFiles(srcDir)) {
      for (const match of (await readFile(f, 'utf8')).matchAll(/talent_(?:rd|gd|write)_[a-z0-9_]+/g)) kinds.add(match[0]);
    }
    // Hire kinds moved to the people-payroll consumer home
    // (retire.talent.residual-writers); the union census stays pinned.
    for (const match of (await readFile(handoffs, 'utf8')).matchAll(/talent_(?:rd|gd|write)_[a-z0-9_]+/g)) kinds.add(match[0]);
    expect(kinds.size).toBe(36);
    for (const kind of kinds) expect(rust, kind).toContain(kind);
    // Dynamic owner-source image/witness kinds built in purchases.ts.
    for (const prefix of ['talent_rd_', 'talent_gd_'] as const) {
      for (const target of ['requisition', 'candidate', 'application', 'proposal', 'offer', 'handoff'] as const) {
        for (const suffix of ['', '_file'] as const) {
          const kind = `${prefix}${target}_source_image${suffix}`;
          expect(rust, kind).toContain(kind);
        }
      }
    }
  });

  it('keeps the retained transports strict and fail-closed with no caller SQL', async () => {
    const read = await readFile(readTransport, 'utf8');
    expect(read).toContain("'NATIVE_TALENT_READ_UNAVAILABLE'");
    expect(read).toContain('statements.length !== 1');
    expect(read).toContain('const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);');
    expect(read).not.toContain('.prepare(');

    const exec = await readFile(execTransport, 'utf8');
    expect(exec).toContain('accepts no SQL and keeps no TypeScript fallback');
    expect(exec).toContain("'NATIVE_TALENT_READ_UNAVAILABLE'");
    expect(exec).toContain('const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);');
    expect(exec).not.toContain('.prepare(');

    const detail = await readFile(detailPage, 'utf8');
    expect(detail).toContain("'NATIVE_TALENT_DETAIL_UNAVAILABLE'");
    expect(detail).toContain("'NATIVE_TALENT_CONFIGURATION_INVALID'");
    expect(detail).toContain('const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);');
    expect(detail).not.toContain('.prepare(');
  });

  // The privacy workspace runtime was deleted over the mounted native GET
  // (W268); the public facade is type-only. Pin that state and the native
  // route so restoring a runtime or deleting the facade must update this
  // test together with its out-of-lane runtime callers (talent-ui page and
  // the talent integration suite), which the lead owns.
  it('keeps candidate privacy type-only over the mounted native GET route', async () => {
    const facade = await readFile(privacyFacade, 'utf8');
    expect(facade).toContain('export declare const candidatePrivacyWorkspace');
    const http = await readFile(httpRegistry, 'utf8');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/talent/candidates/{candidate_id}/privacy"');
    expect(http).toContain('get(read_candidate_privacy)');
  });
});
