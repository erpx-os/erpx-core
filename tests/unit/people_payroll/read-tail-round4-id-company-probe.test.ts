import { describe, expect, test } from 'vitest';
import { readdirSync, readFileSync } from 'node:fs';
import { ppRdRound4ByProjectionIdCompany } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-round4-sources';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8',
);

/** The retired r23 by-id/by-company probes now live in the native read registry. */
const retiredProbes: [string, string, number][] = [
  ['people_payroll_rd_leave_type_id_company_exists', 'SELECT 1 FROM leave_types WHERE id=? AND company_id=?', 2],
  ['people_payroll_rd_hr_engagement_id_company_exists', 'SELECT 1 FROM hr_engagements WHERE id=? AND company_id=?', 2],
];

describe('People Payroll round-4 by-id/by-company probe family', () => {
  test('one canonical builder renders all three former literals byte-identically', () => {
    expect(ppRdRound4ByProjectionIdCompany('1', 'leave_types')).toBe('SELECT 1 FROM leave_types WHERE id=? AND company_id=?');
    expect(ppRdRound4ByProjectionIdCompany('1', 'hr_engagements')).toBe('SELECT 1 FROM hr_engagements WHERE id=? AND company_id=?');
    expect(ppRdRound4ByProjectionIdCompany('timezone', 'hr_pay_groups')).toBe('SELECT timezone FROM hr_pay_groups WHERE id=? AND company_id=?');
    const rs = src('native_read_sql.rs');
    for (const [kind, literal, binds] of retiredProbes) {
      expect(rs, kind).toContain(`"${kind}"`);
      const at = rs.indexOf(`sql: "${literal}"`);
      expect(at, literal).toBeGreaterThanOrEqual(0);
      expect(rs.slice(at, at + literal.length + 120), literal).toContain(`bind_count: ${binds},`);
    }
    for (const sql of [
      ...retiredProbes.map(([, literal]) => literal),
      ppRdRound4ByProjectionIdCompany('timezone', 'hr_pay_groups'),
    ]) {
      expect((sql.match(/\?/g) ?? []).length).toBe(2);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the retired probes moved to native kinds and no caller keeps an inline copy', () => {
    const r23 = src('pp-read-tail-r23-sources.ts');
    expect(r23).not.toContain("from './pp-read-tail-round4-sources'");
    expect(r23).not.toContain('PP_RD23_LEAVE_TYPES_ID_COMPANY_EXISTS');
    expect(r23).not.toContain('PP_RD23_HR_ENGAGEMENTS_ID_COMPANY_EXISTS');
    expect(src('payroll-readiness.ts')).not.toContain('SELECT timezone FROM hr_pay_groups WHERE id=? AND company_id=?');
    const leave = src('leave-self-service.ts');
    expect(leave).toContain('people_payroll_rd_leave_type_id_company_exists');
    expect(leave).toContain('people_payroll_rd_hr_engagement_id_company_exists');
    const canonical = src('pp-read-tail-round4-sources.ts');
    expect((canonical.match(/export const /g) ?? []).length).toBe(1);
    expect((canonical.match(/SELECT /g) ?? []).length).toBe(0);
    expect(canonical).not.toContain('@erpx/server-');
  });

  test('the fold lowers the owner SELECT count below 1144', () => {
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
    expect(total).toBeLessThan(1144);
    expect(total).toBeLessThanOrEqual(1142);
  });
});