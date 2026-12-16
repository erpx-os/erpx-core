import {describe,expect,test} from 'vitest';
import {readFileSync,existsSync} from 'node:fs';

const dir = new URL('../../../modules/people-payroll/server/src/adapters/', import.meta.url);
const src = (name: string) => readFileSync(new URL(name, dir), 'utf8');

describe('People Payroll read-tail r17 byte-identical dedupe', () => {
  const file = src('people-directory-page.ts');

  test('the directory CTE carries no TypeScript SQL (owner-native kind)', () => {
    expect(file).not.toContain('const directoryCte');
    expect(file).not.toContain('WITH accounts AS (');
    expect(file).not.toContain('jsonb_to_recordset');
    expect(file.match(/SELECT /g) ?? []).toHaveLength(0);
  });

  test('page port plans the owner-native CTE kind and passes planned values', () => {
    expect(file).toContain("nativePeoplePayrollReadPlan('people_payroll_rd_directory_page_cte',args)");
    expect(file).toContain('[...planned.values,...filteredArgs]');
    expect(file).not.toContain('const sql = directoryCte;');
    expect(file).not.toContain('const sql = `WITH accounts AS (');
  });

  test('exported keys are unchanged', () => {
    expect(file).toContain('export async function peopleDirectoryPage(');
    expect(file).toContain('export type {DirectoryQuery}');
  });

  test('gpo-sources orphan adapter, barrel and package exports are removed', () => {
    expect(existsSync(new URL('gpo-sources.ts', dir))).toBe(false);
    expect(existsSync(new URL('../public/gpo-sources.ts', dir))).toBe(false);
    const pkg = readFileSync(new URL('../../../modules/people-payroll/server/package.json', import.meta.url), 'utf8');
    expect(pkg).not.toContain('"./adapters/gpo-sources"');
    expect(pkg).not.toContain('"./public/gpo-sources"');
  });
});
