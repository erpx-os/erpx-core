import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const file = new URL('../../../modules/people-payroll/server/src/adapters/people-handoffs.ts', import.meta.url);
const registry = new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url);
const writeRegistry = new URL('../../../modules/talent/server/src/adapters/native_talent_write_sql.rs', import.meta.url);
const srcDir = new URL('../../../modules/talent/server/src/', import.meta.url);

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('talent read-tail r29 assertion EXISTS guard family dedupe', () => {
  it('registers the hire-source and not-consumed guards natively', async () => {
    const native = await readFile(registry, 'utf8');
    expect(native).toContain('pub const GD_HIRE_SOURCE: &str = "talent_gd_hire_source"');
    expect(native).toContain('pub const GD_HIRE_NOT_CONSUMED: &str = "talent_gd_hire_not_consumed"');
    expect(native).toContain('condition: "EXISTS(SELECT 1 FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id JOIN talent_candidates c ON c.id=h.candidate_id WHERE h.id=? AND h.company_id=?');
    expect(native).toContain('condition: "NOT EXISTS(SELECT 1 FROM talent_hire_consumption_receipts WHERE handoff_id=?)"');
    expect(native).toContain('bind_count: 5,');
  });

  it('routes both guards and the candidate row fence through the native transport', async () => {
    const text = await readFile(file, 'utf8');
    expect(text).toContain('nativeTalentGuard(database,args[0],args[1],"talent_gd_hire_source",args.slice(2))');
    expect(text).toContain('nativeTalentGuard(database,args[0],args[1],"talent_gd_hire_not_consumed",args.slice(2))');
    expect(text).toContain('nativeTalentStatement(database,"talent_rd_consume_hire_candidate_lock",args)');
    expect(text).not.toContain('existsAssertion');
    expect(text).not.toMatch(/FOR\s+SHARE|FOR\s+UPDATE|LOCK TABLE|pg_advisory/i);
  });

  it('keeps source consumers and binds unchanged', async () => {
    const text = await readFile(file, 'utf8');
    for (const ref of [
      'guard9(...args) { return nativeTalentGuard(database,args[0],args[1],"talent_gd_hire_source",args.slice(2)); }',
      'guard10(...args) { return nativeTalentGuard(database,args[0],args[1],"talent_gd_hire_not_consumed",args.slice(2)); }',
      "executeNativeFirst<Source>(database,await nativeTalentPlan('talent_rd_hire_source_row',args))",
      "(await executeNativeAll<Record<string,unknown>>(database,await nativeTalentPlan('talent_rd_hire_handoff_queue',args))).results",
      "nativeTalentWriteStatement(database,'talent_write_hire_consumption_receipt',args)",
    ]) expect(text, ref).toContain(ref);
  });

  it('lowers the talent owner SELECT KPI strictly below the recorded 50 r28 baseline to 0', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(40);
  });

  // OCW933 zero-residual pin: the r29 BEFORE=50 family was cut over by the
  // later native read rounds, so no TS statement of any kind may remain and
  // every kind a retained TS facade names must resolve in the Rust registry.
  it('carries no TS SQL token of any statement kind', async () => {
    const sqlToken = /\bSELECT\b|\bINSERT\s+INTO\b|\bUPDATE\s+\w+\s+SET\b|\bDELETE\s+FROM\b|\bTRUNCATE\b|\bLOCK\s+TABLE\b|\bFOR\s+(?:UPDATE|SHARE)\b|pg_advisory_xact_lock/i;
    for (const f of await tsFiles(srcDir)) expect(await readFile(f, 'utf8'), f).not.toMatch(sqlToken);
  });

  it('registers every TS talent kind in the native Rust registries', async () => {
    const rust = `${await readFile(registry, 'utf8')}\n${await readFile(writeRegistry, 'utf8')}`;
    const kinds = new Set<string>();
    for (const f of await tsFiles(srcDir)) {
      for (const match of (await readFile(f, 'utf8')).matchAll(/talent_(?:rd|gd|write)_[a-z0-9_]+/g)) kinds.add(match[0]);
    }
    // Hire kinds moved to the people-payroll consumer home
    // (retire.talent.residual-writers); the union census stays pinned.
    for (const match of (await readFile(file, 'utf8')).matchAll(/talent_(?:rd|gd|write)_[a-z0-9_]+/g)) kinds.add(match[0]);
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
});
