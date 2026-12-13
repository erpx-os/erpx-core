import {describe,expect,test,vi,beforeEach,afterEach} from 'vitest';
vi.mock('server-only', () => ({}));
const { nativeRequest } = vi.hoisted(() => ({ nativeRequest: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
import {readFileSync} from 'node:fs';
import {PP_RD15_PEOPLE_SNAPSHOT_SQL} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r15-sources';
const PEOPLE_PAYROLL_RD_FINAL_PAY_VALID = 'people_payroll_rd_final_pay_valid';
import {finalPayCancellationValid} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r53-native';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
// Verbatim retired literals from pp-read-tail-r15-sources.ts at BEFORE=975.
// Byte-identity oracles only.
const SNAPSHOT = 'SELECT id,company_id,user_id,status,version,merged_into_id FROM hr_people';
const VALID = 'SELECT hr_final_pay_cancellation_valid(?) valid';
const envKey = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const original = process.env[envKey];
beforeEach(() => {
  process.env[envKey] = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44993', timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
  });
});
afterEach(() => {
  if (original === undefined) delete process.env[envKey];
  else process.env[envKey] = original;
  nativeRequest.mockReset();
});

describe('People Payroll read-tail r15 byte-identical dedupe', () => {
  test('the remaining shared fragment owns the exact read-only literal', () => {
    expect(PP_RD15_PEOPLE_SNAPSHOT_SQL).toBe(SNAPSHOT);
    expect(SNAPSHOT.toUpperCase()).toMatch(/^SELECT /);
    expect(SNAPSHOT).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(src('benefits-owner-facts.ts'), 'benefits-owner-facts.ts').toContain('PP_RD15_PEOPLE_SNAPSHOT_SQL');
    expect(src('benefits-owner-facts.ts'), 'benefits-owner-facts.ts').not.toContain(SNAPSHOT);
    expect(src('package-obligations.ts'), 'package-obligations.ts').not.toContain('PP_RD15_PEOPLE_SNAPSHOT_SQL');
    expect(src('package-obligations.ts'), 'package-obligations.ts').not.toContain('peoplePackageSettlementSources');
    const s = src('pp-read-tail-r15-sources.ts');
    expect(s).not.toContain(SNAPSHOT);
    expect(s.split(SNAPSHOT)).toHaveLength(1);
    // The exact bytes now live once in the Rust-owned JSON contract.
    const contract = JSON.parse(src('pp-read-tail-r15-sources.json')) as { ppRd15PeopleSnapshot: string };
    expect(contract.ppRd15PeopleSnapshot).toBe(SNAPSHOT);
  });

  test('the retired final-pay validity read is one owner-native kind, not TS SQL', () => {
    expect(PEOPLE_PAYROLL_RD_FINAL_PAY_VALID).toBe('people_payroll_rd_final_pay_valid');
    const registry = src('native_read_sql.rs');
    expect(registry).toContain(`pub const RD_FINAL_PAY_VALID: &str = "${PEOPLE_PAYROLL_RD_FINAL_PAY_VALID}";`);
    expect(registry).toContain(`const SQL_FINAL_PAY_VALID: &str = ${JSON.stringify(VALID)};`);
    expect(registry).toContain('kind: RD_FINAL_PAY_VALID,');
    expect(registry).toContain('READ_FINAL_PAY_VALID,');
    const wrapper = src('pp-read-tail-r53-native.ts');
    expect(wrapper).toContain("'people_payroll_rd_final_pay_valid', [id], db");
    const caller = src('final-pay-cancellation.ts');
    expect(caller).toContain("from './pp-read-tail-r53-native'");
    expect(caller).toContain('finalPayCancellationValid(database,m.source.id)');
    expect(caller).toContain('finalPayCancellationValid(database,id)');
    expect(caller).not.toContain('PP_RD15_FINAL_PAY_VALID_SQL');
    expect(caller).not.toContain(VALID);
    expect(src('pp-read-tail-r15-sources.ts')).not.toContain('PP_RD15_FINAL_PAY_VALID_SQL');
    expect(src('pp-read-tail-r15-sources.ts')).not.toContain(VALID);
  });

  test('the wrapper sends its exact kind/bind and runs the planned statement on the caller unit', async () => {
    const planned = (values: unknown[]) => new Response(JSON.stringify({
      data: { statements: [{ sql: VALID, values }] },
    }), { status: 200, headers: { 'content-type': 'application/json' } });
    nativeRequest
      .mockResolvedValueOnce(planned(['prep-1']))
      .mockResolvedValueOnce(planned(['prep-2']));
    const prepared: string[] = [];
    const bound: unknown[][] = [];
    let calls = 0;
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return { bind(...values: unknown[]) { bound.push(values); return this; }, async all() { calls += 1; return { results: calls === 1 ? [{ valid: true }] : [], success: true, meta: { changes: 0, duration: 0 } }; } };
      },
    };
    expect(await finalPayCancellationValid(db as never, 'prep-1')).toBe(true);
    expect(await finalPayCancellationValid(db as never, 'prep-2')).toBeUndefined();
    expect(nativeRequest).toHaveBeenCalledTimes(2);
    const [url, init] = nativeRequest.mock.calls[0] as unknown as [URL, { body: string }];
    expect(url.pathname).toBe('/api/v1/holdings/acme/people-payroll/command-plan');
    expect(JSON.parse(init.body)).toMatchObject({ kind: PEOPLE_PAYROLL_RD_FINAL_PAY_VALID, values: ['prep-1'] });
    expect(prepared).toEqual([VALID, VALID]);
    expect(bound).toEqual([['prep-1'], ['prep-2']]);
  });
});