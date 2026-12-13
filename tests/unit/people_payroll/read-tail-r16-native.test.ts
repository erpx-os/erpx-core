import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

vi.mock('server-only', () => ({}));

// Byte oracle copied verbatim from the former inline JOIN literal in
// adapters/pp-read-tail-r16-sources.ts at HEAD a89890f2ec (235 chars; the
// older 267-char comment was stale). The Rust-owned JSON contract must
// reproduce it exactly.
const JOIN = 'JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p';

import { PP_RD16_HR_PEOPLE_P_JOIN_SQL } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r16-sources';

const read = (rel: string) => readFileSync(new URL(`../../../${rel}`, import.meta.url), 'utf8');
const adapter = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('People Payroll read-tail r16 hr_people JOIN source (next-read-family)', () => {
  test('TS export renders the former inline JOIN byte-identically', () => {
    expect(JOIN).toHaveLength(235);
    expect(PP_RD16_HR_PEOPLE_P_JOIN_SQL).toBe(JOIN);
    expect(JOIN.match(/SELECT /g)).toHaveLength(1);
    expect(JOIN).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(JOIN).not.toContain('?');
    expect(JOIN).not.toContain('$');
  });

  test('Rust owns the contract and the TS adapter carries no statement token', () => {
    const contract = JSON.parse(adapter('pp-read-tail-r16-sources.json')) as { ppRd16HrPeoplePJoin: string };
    expect(contract.ppRd16HrPeoplePJoin).toBe(JOIN);
    const rust = adapter('pp_read_tail_r16_sources.rs');
    expect(rust).toContain('include_str!("pp-read-tail-r16-sources.json")');
    expect(rust).toContain('pub fn pp_rd16_hr_people_p_join()');
    expect(rust).toContain('235');
    const port = readFileSync(new URL('../../../modules/people-payroll/server/src/public/pp_read_tail_r16_sources.rs', import.meta.url), 'utf8');
    expect(port).toContain('pp_rd16_hr_people_p_join');
    expect(port).toContain('PP_READ_TAIL_R16_SOURCES_JSON');
    const ts = adapter('pp-read-tail-r16-sources.ts');
    expect(ts).not.toContain('SELECT ');
    expect(ts).toContain('pp-read-tail-r16-sources.json');
    expect(ts).toContain('export const PP_RD16_HR_PEOPLE_P_JOIN_SQL = contract.ppRd16HrPeoplePJoin;');
  });

  test('the sole runtime consumer still embeds the same JOIN text via import', () => {
    const consumer = adapter('identity-snapshot-sources.ts');
    expect(consumer).toContain("import {PP_RD16_HR_PEOPLE_P_JOIN_SQL} from './pp-read-tail-r16-sources'");
    expect(consumer).not.toContain(JOIN);
    expect(consumer).toContain('"executive_report_sources_hr_people_p_join": PP_RD16_HR_PEOPLE_P_JOIN_SQL');
  });

  test('retirement census drops strictly below BEFORE=99', () => {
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
    expect(total).toBeLessThan(99);
    expect(total).toBeLessThanOrEqual(98);
  });
});
