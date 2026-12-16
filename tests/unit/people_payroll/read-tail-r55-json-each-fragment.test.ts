import { describe, expect, test } from 'vitest';
import { readdirSync, readFileSync } from 'node:fs';

const fragment = ' IN(SELECT value FROM erpx_json_each(?))';

describe('People Payroll r55 json-each list predicate family', () => {
  test('the Rust registries own the byte-identical fragment in list instances', () => {
    const reads = readFileSync(new URL('../../../modules/people-payroll/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    const guards = readFileSync(new URL('../../../modules/people-payroll/server/src/adapters/native_guard_sql.rs', import.meta.url), 'utf8');
    expect(reads + guards).toContain(fragment);
    expect(fragment).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('the family fold lowers the owner SELECT count below 1151', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) files.push(path);
      }
    };
    walk(root);
    const total = files.reduce((n, path) => n + (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1151);
    expect(total).toBeLessThanOrEqual(1150);
  });
});
