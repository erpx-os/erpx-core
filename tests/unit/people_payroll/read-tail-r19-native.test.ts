import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

vi.mock('server-only', () => ({}));

// Byte oracle copied verbatim from the former inline FROM literal in
// adapters/pp-read-tail-r19-sources.ts at HEAD f17484b081 (235 chars).
// The Rust-owned JSON contract must reproduce it exactly.
const FROM = 'FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p';

import { PP_RD19_HR_PEOPLE_P_FROM_SQL } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r19-sources';

const read = (rel: string) => readFileSync(new URL(`../../../${rel}`, import.meta.url), 'utf8');
const adapter = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('People Payroll read-tail r19 hr_people FROM source (next-read-family)', () => {
  test('TS export renders the former inline FROM byte-identically', () => {
    expect(FROM).toHaveLength(235);
    expect(PP_RD19_HR_PEOPLE_P_FROM_SQL).toBe(FROM);
    expect(FROM.match(/SELECT /g)).toHaveLength(1);
    expect(FROM).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(FROM).not.toContain('?');
    expect(FROM).not.toContain('$');
  });

  test('Rust owns the contract and the TS adapter carries no statement token', () => {
    const contract = JSON.parse(adapter('pp-read-tail-r19-sources.json')) as { ppRd19HrPeoplePFrom: string };
    expect(contract.ppRd19HrPeoplePFrom).toBe(FROM);
    const rust = adapter('pp_read_tail_r19_sources.rs');
    expect(rust).toContain('include_str!("pp-read-tail-r19-sources.json")');
    expect(rust).toContain('pub fn pp_rd19_hr_people_p_from()');
    expect(rust).toContain('235');
    const port = readFileSync(new URL('../../../modules/people-payroll/server/src/public/pp_read_tail_r19_sources.rs', import.meta.url), 'utf8');
    expect(port).toContain('pp_rd19_hr_people_p_from');
    expect(port).toContain('PP_READ_TAIL_R19_SOURCES_JSON');
    const ts = adapter('pp-read-tail-r19-sources.ts');
    expect(ts).not.toContain('SELECT ');
    expect(ts).toContain('pp-read-tail-r19-sources.json');
    expect(ts).toContain('export const PP_RD19_HR_PEOPLE_P_FROM_SQL = contract.ppRd19HrPeoplePFrom;');
  });

  test('the sole runtime consumer file still embeds the same FROM text via import', () => {
    const consumer = adapter('identity-snapshot-sources.ts');
    expect(consumer).toContain("import {PP_RD19_HR_PEOPLE_P_FROM_SQL} from './pp-read-tail-r19-sources'");
    expect(consumer).not.toContain(FROM);
    expect(consumer).toContain('"account_access_hr_people_p_from": PP_RD19_HR_PEOPLE_P_FROM_SQL');
    expect(consumer.match(/PP_RD19_HR_PEOPLE_P_FROM_SQL/g)).toHaveLength(4);
  });

  test('retirement census drops strictly below BEFORE=98', () => {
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
    expect(total).toBeLessThan(98);
    expect(total).toBeLessThanOrEqual(97);
  });
});
