import { describe, expect, test, vi, beforeEach, afterEach } from 'vitest';
vi.mock('server-only', () => ({}));
import { readFileSync, readdirSync } from 'node:fs';
import { ppReadConfig, startNativeTransport, wireRequests, type NativeRequest, type NativeTransport } from '../../support/native-transport/server';
const PEOPLE_PAYROLL_RD_COUNTRY_PACKS = 'people_payroll_rd_country_packs';
const PEOPLE_PAYROLL_RD_PAYROLL_POSTING_ACCOUNT_MAPPINGS = 'people_payroll_rd_payroll_posting_account_mappings';
const PEOPLE_PAYROLL_RD_THAI_STATUTORY_EMPLOYEES = 'people_payroll_rd_thai_statutory_employees';
import {
  countryPacks,
  payrollPostingAccountMappings,
  thaiStatutoryEmployees,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r65-native';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/${name}`, import.meta.url), 'utf8',
);
const rust = () => src('adapters/native_read_sql.rs');

// Verbatim retired literals from people-payroll.ts:230/356 and
// payroll-statutory.ts:44 at BEFORE=1137. Byte-identity oracles only.
const packs = 'SELECT id,country_code,version,status,effective_from,effective_to,adapter_id,source_digest,record_version,export_formats_json,validated_by,updated_at FROM hr_country_packs ORDER BY country_code,version DESC';
const employees = "SELECT e.id,e.version,e.status,e.worker_type,e.employment_type,p.legal_name FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=? AND e.currency='THB' AND e.worker_type='employee' ORDER BY p.legal_name,e.id";
const mappings = "SELECT id,pay_group_id,chart_id,accounts_json,status,version,created_by,approved_by FROM hr_payroll_account_mappings WHERE company_id=? AND status IN ('draft','approved') ORDER BY pay_group_id,created_at DESC";

const cases = [
  { name: 'country-packs', kind: PEOPLE_PAYROLL_RD_COUNTRY_PACKS, sql: packs, binds: 0, values: [] as unknown[], rs: 'COUNTRY_PACKS', run: (db: never) => countryPacks(db) },
  { name: 'thai-employees', kind: PEOPLE_PAYROLL_RD_THAI_STATUTORY_EMPLOYEES, sql: employees, binds: 1, values: ['company-1'], rs: 'THAI_STATUTORY_EMPLOYEES', run: (db: never) => thaiStatutoryEmployees(db, 'company-1') },
  { name: 'posting-mappings', kind: PEOPLE_PAYROLL_RD_PAYROLL_POSTING_ACCOUNT_MAPPINGS, sql: mappings, binds: 1, values: ['company-1'], rs: 'PAYROLL_POSTING_ACCOUNT_MAPPINGS', run: (db: never) => payrollPostingAccountMappings(db, 'company-1') },
];

type Case = typeof cases[number];
const envKey = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const original = process.env[envKey];
/** Every kind/bind pair the owner transport received, in arrival order. */
let bodies: { kind: string; values: unknown[] }[] = [];
/** The case whose SQL the owner responder currently plans. */
let current: Case = cases[0]!;
let server: NativeTransport;

beforeEach(async () => {
  server = await startNativeTransport();
  process.env[envKey] = ppReadConfig(server);
  // Answer with the case under test and echo the caller's binds back as the
  // planned statement values, then keep answering so a wrapper may read twice.
  const respond = (request: NativeRequest) => {
    const body = JSON.parse(request.body) as { kind: string; values: unknown[] };
    bodies.push({ kind: body.kind, values: body.values });
    server.enqueue(respond);
    return { body: { data: { statements: [{ sql: current.sql, values: body.values }] } } };
  };
  server.enqueue(respond);
});
afterEach(async () => {
  if (original === undefined) delete process.env[envKey];
  else process.env[envKey] = original;
  await server.close();
});

const fakeDb = () => {
  const bound: unknown[][] = [];
  const prepared: string[] = [];
  const db = {
    prepare(sql: string) {
      prepared.push(sql);
      return {
        bind(...values: unknown[]) { bound.push(values); return this; },
        async all() { return { results: [], success: true, meta: { changes: 0, duration: 0 } }; },
        async first() { return null; },
      };
    },
    async batch() { return [{ results: [{ id: 'row-1' }], success: true, meta: { changes: 0, duration: 0 } }]; },
    async exec() { return { count: 0, duration: 0 }; },
  };
  return { db, bound, prepared };
};

describe('People Payroll r65 payroll-settings native read family', () => {
  test('bridge constants are allow-listed discriminators, not SQL', () => {
    expect(PEOPLE_PAYROLL_RD_COUNTRY_PACKS).toBe('people_payroll_rd_country_packs');
    expect(PEOPLE_PAYROLL_RD_THAI_STATUTORY_EMPLOYEES).toBe('people_payroll_rd_thai_statutory_employees');
    expect(PEOPLE_PAYROLL_RD_PAYROLL_POSTING_ACCOUNT_MAPPINGS).toBe('people_payroll_rd_payroll_posting_account_mappings');
    for (const c of cases) expect(c.kind, c.name).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR\s+UPDATE|FOR\s+SHARE/);
  });

  test('Rust registry plans the retired literals byte-for-byte with exact bind arity', () => {
    const registry = rust();
    for (const c of cases) {
      expect(c.sql.match(/\?/g) ?? [], c.name).toHaveLength(c.binds);
      expect(registry, c.name + ' kind').toContain(`"${c.kind}"`);
      expect(registry, c.name + ' literal').toContain(`const SQL_${c.rs}: &str = ${JSON.stringify(c.sql)};`);
      const start = registry.indexOf(`const READ_${c.rs}: NativeReadStatement`);
      expect(start, c.name + ' statement').toBeGreaterThan(-1);
      expect(registry.slice(start, start + 320), c.name + ' bind count').toContain(`bind_count: ${c.binds},`);
      expect(registry, c.name + ' registry entry').toContain(`READ_${c.rs},`);
    }
    expect(registry.match(/^const READ_[A-Z_]+: NativeReadStatement =/gm) ?? []).toHaveLength(685);
    expect(registry).toContain('assert_eq!(READS.len(), 702);');
  });

  test('each wrapper sends its exact kind/binds and runs the planned statement on the caller unit', async () => {
    for (const c of cases) {
      current = c;
      bodies = [];
      const { db, bound, prepared } = fakeDb();
      await c.run(db as never);

      expect(bodies, c.name).toEqual([{ kind: c.kind, values: c.values }]);
      expect(bound, c.name + ' caller unit binds').toEqual([c.values]);
      expect(prepared, c.name + ' planned literal').toEqual([c.sql]);
      const [url, init] = wireRequests(server).at(-1)!;
      expect(url).toBe(`${server.baseUrl}/api/v1/holdings/acme/people-payroll/command-plan`);
      expect(init.headers.origin).toBe('https://acme.example.com');
      expect(init.headers.host).toBe('acme.example.com');
    }
  });

  test('former inline callers delegate and keep no local SQL', () => {
    const payroll = src('adapters/people-payroll.ts');
    expect(payroll).toContain("import { countryPacks, payrollPostingAccountMappings } from './pp-read-tail-r65-native';");
    expect(payroll).toContain('readListCountryPacksEffect() { return countryPacks(database); }');
    expect(payroll).toContain('readPayrollPostingOptionsChartsperiodsmappingsgroups3(companyId: string) { return payrollPostingAccountMappings(database, companyId); }');
    const statutory = src('adapters/payroll-statutory.ts');
    expect(statutory).toContain("import { thaiStatutoryEmployees } from './pp-read-tail-r65-native';");
    expect(statutory).toContain('employees(companyId: string) { return thaiStatutoryEmployees(database, companyId); }');
    for (const literal of [packs, employees, mappings]) {
      expect(payroll).not.toContain(literal);
      expect(statutory).not.toContain(literal);
    }
    const wrapper = src('adapters/pp-read-tail-r65-native.ts');
    expect(wrapper).not.toContain('SELECT ');
    expect(wrapper.match(/nativePeoplePayrollReadAll</g) ?? []).toHaveLength(3);
  });

  test('the cut moves the owner SELECT pin from 1137 to 1134', () => {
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
    expect(total).toBeLessThan(1137);
    expect(total).toBe(14);
  });
});
