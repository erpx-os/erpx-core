import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

vi.mock('server-only', () => ({}));

// Byte oracle copied verbatim from the former inline snapshot literal in
// adapters/pp-read-tail-r15-sources.ts at HEAD 52f6ee325a (73 chars). The
// Rust-owned JSON contract must reproduce it exactly.
const SNAPSHOT = 'SELECT id,company_id,user_id,status,version,merged_into_id FROM hr_people';

import { PP_RD15_PEOPLE_SNAPSHOT_SQL } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r15-sources';

const read = (rel: string) => readFileSync(new URL(`../../../${rel}`, import.meta.url), 'utf8');
const adapter = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('People Payroll read-tail r15 people snapshot source (next-read-family)', () => {
  test('TS export renders the former inline snapshot byte-identically', () => {
    expect(SNAPSHOT).toHaveLength(73);
    expect(PP_RD15_PEOPLE_SNAPSHOT_SQL).toBe(SNAPSHOT);
    expect(SNAPSHOT.match(/SELECT /g)).toHaveLength(1);
    expect(SNAPSHOT).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(SNAPSHOT).not.toContain('?');
    expect(SNAPSHOT).not.toContain('$');
  });

  test('Rust owns the contract and the TS adapter carries no statement token', () => {
    const contract = JSON.parse(adapter('pp-read-tail-r15-sources.json')) as { ppRd15PeopleSnapshot: string };
    expect(contract.ppRd15PeopleSnapshot).toBe(SNAPSHOT);
    const rust = adapter('pp_read_tail_r15_sources.rs');
    expect(rust).toContain('include_str!("pp-read-tail-r15-sources.json")');
    expect(rust).toContain('pub fn pp_rd15_people_snapshot()');
    expect(rust).toContain('73');
    const port = readFileSync(new URL('../../../modules/people-payroll/server/src/public/pp_read_tail_r15_sources.rs', import.meta.url), 'utf8');
    expect(port).toContain('pp_rd15_people_snapshot');
    expect(port).toContain('PP_READ_TAIL_R15_SOURCES_JSON');
    const ts = adapter('pp-read-tail-r15-sources.ts');
    expect(ts).not.toContain('SELECT ');
    expect(ts).toContain('pp-read-tail-r15-sources.json');
    expect(ts).toContain('export const PP_RD15_PEOPLE_SNAPSHOT_SQL = contract.ppRd15PeopleSnapshot;');
  });

  test('the sole runtime consumer still embeds the same snapshot text', () => {
    const consumer = adapter('benefits-owner-facts.ts');
    expect(consumer).toContain('PP_RD15_PEOPLE_SNAPSHOT_SQL');
    expect(consumer).not.toContain(SNAPSHOT);
    expect(consumer).toContain('people:PP_RD15_PEOPLE_SNAPSHOT_SQL');
  });

  test('retirement census drops strictly below BEFORE=100', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(100);
    expect(total).toBeLessThanOrEqual(99);
  });
});
