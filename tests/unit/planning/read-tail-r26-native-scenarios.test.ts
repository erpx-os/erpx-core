import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const pub = (name: string) => readFileSync(resolve(srcRoot, 'public', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const norm = (text: string) => text.replace(/\s+/g, '');

/** The registry statement with its `?` markers in native positional form. */
const nativeBinds = (sql: string) =>
  sql.split('?').map((part, index) => (index === 0 ? part : `$${index}${part}`)).join('');

describe('Planning r26 scenarios-list native cutover', () => {
  test('scenarios is served by the owner route and emits no TS SQL', () => {
    const caller = src('scenarios.ts');
    expect(caller).toContain('nativePlanningLane36Scenarios(companyId,branchId)');
    expect(caller).not.toContain('nativeScenarios(');
    expect(caller).toContain('nativePlanningLane36Scenario(companyId,branchId,id)'); // singular scenario is lane-36 native-owned
    expect(caller).not.toContain('nativeScenario(');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-list-sql.ts'))).toBe(false);
    expect(caller).not.toContain('p.*,s.name specification_name');
    expect(caller).not.toMatch(/prepare\(`?\s*SELECT p\.\*/);
  });

  test('the scenarios list kind is retired from the RD transport; lane-36 owns the list', () => {
    const read = src('native-planning-read.ts');
    expect(read).not.toContain('PLANNING_RD_SCENARIOS'); expect(read).not.toContain("'command-sources.scenarios',"); // W304: list retired from the TS bridge; scenarios.ts delegates to lane-36
    expect(read).not.toContain("export const PLANNING_RD_SCENARIO = 'command-sources.scenario';"); // singular RD token retired zero-caller; lane-36 rows route owns the scenario row
    expect(read).not.toContain('PLANNING_RD_SCENARIO,');
    expect(pub('read_source.rs')).not.toContain('pub const RD_SCENARIO: &str = "command-sources.scenario";'); // Rust kind retired with the TS token (lane 199 lead)
    const client = src('native-lane-36/client.ts');
    expect(client).not.toContain('nativeScenarios');
    expect(client).not.toContain("| 'scenarios'");
    expect(client).not.toContain('SCENARIO_LIST_KEYS');
    expect(client.match(/db\.prepare/g) ?? []).toHaveLength(0);
  });

  test('the native owner statement is the byte-exact registered scenarios plan', () => {
    const registry = pub('read_source.rs');
    const declared = registry.match(/const SQL_SCENARIOS: &str = concat!\(([^;]*)\);/)?.[1] ?? '';
    const registered = (declared.match(/"([^"]*)"/g) ?? []).map(part => part.slice(1, -1)).join('');
    expect(registered).toContain('SELECT p.*,s.name specification_name');
    const postgres = src('native_lane_36/postgres.rs');
    expect(norm(postgres)).toContain(norm(nativeBinds(registered)));
    expect(postgres).toContain('pub const SCENARIOS_SQL: &str');
    expect(postgres).toContain('"scenarios" => Some(SCENARIOS_SQL)');
  });

  test('the registry binds the retired kind to the native statement oracle', () => {
    const registry = pub('read_source.rs');
    expect(registry).toContain('include_str!("../adapters/native_lane_36/postgres.rs")');
    expect(registry).toContain('matches!(entry.kind, RD_SCENARIOS | RD_RESOURCES | RD_CALENDAR)');
    expect(registry).toContain('native_binds(entry.sql)');
  });

  test('retirement:ts-statements drops to 0', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // The final single-line TS SELECT builder was deleted with the
    // package-fact/guard/calendar/attachment wrappers; no TS SQL remains.
    expect(total).toBe(0);
    expect(total).toBeLessThan(13);
  });
});
