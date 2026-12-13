import { createHash } from 'node:crypto';
import { existsSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { createServer, type Server } from 'node:http';
import { afterEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// The lane-32 transport helpers are module-private (lane 208); the client is
// exercised through the live benefitPayrollInputs entry point with the env
// config contract and a loopback owner listener.
import { benefitPayrollInputs } from '../../../modules/benefits/server/src/adapters/native-lane-32/client';

const ENV = 'ERPX_NATIVE_BENEFITS_LANE32_CONFIG';
const args = {
  engagementId: 'engagement-1',
  currency: 'THB',
  periodEnd: '2026-12-31',
  periodStart: '2026-01-01',
};
const row = {
  id: 'input-1',
  plan_name: 'Family plan',
  employee_deduction_minor: 100,
  employer_cost_minor: 200,
  source_election_version: 3,
};
const db = {} as never;
const configFor = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`,
  host: 'acme.example.com',
  holdingSlug: 'acme',
  origin: 'https://acme.example.com',
  timeoutMs: 1000,
  companyId: 'company-1',
});

let server: Server | undefined;
let responder: () => { status: number; value: unknown } = () => ({ status: 200, value: { inputs: [row] } });
const captured: Array<{ url: string; headers: Record<string, string | string[] | undefined> }> = [];

async function listen(): Promise<number> {
  captured.length = 0;
  server = createServer((req, res) => {
    captured.push({ url: req.url ?? '', headers: req.headers });
    const result = responder();
    res.writeHead(result.status, { 'content-type': 'application/json' });
    res.end(JSON.stringify(result.value));
  });
  await new Promise<void>(resolveListen => server!.listen(0, '127.0.0.1', resolveListen));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('no listener');
  return address.port;
}

afterEach(async () => {
  delete process.env[ENV];
  if (server) {
    server.closeAllConnections?.();
    await new Promise<void>(resolveClose => server!.close(() => resolveClose()));
    server = undefined;
  }
  responder = () => ({ status: 200, value: { inputs: [row] } });
});

describe('native lane-32 Benefits payroll-input client', () => {
  it('accepts only the registered private target and Company scope', async () => {
    const port = await listen();
    process.env[ENV] = configFor(port);
    await expect(benefitPayrollInputs(db, args)).resolves.toEqual({ results: [row] });
    delete process.env[ENV];
    await expect(benefitPayrollInputs(db, args))
      .rejects.toMatchObject({ status: 503, code: 'BENEFIT_PAYROLL_INPUT_READ_UNAVAILABLE' });
    const good = JSON.parse(configFor(port)) as Record<string, unknown>;
    for (const raw of [
      'not json',
      JSON.stringify({ ...good, privateBaseUrl: 'http://127.0.0.1:3100' }),
      JSON.stringify({ ...good, privateBaseUrl: 'http://localhost:44994' }),
      JSON.stringify({ ...good, host: 'other.example.com' }),
      JSON.stringify({ ...good, holdingSlug: 'ACME' }),
      JSON.stringify({ ...good, timeoutMs: 249 }),
    ]) {
      process.env[ENV] = raw;
      await expect(benefitPayrollInputs(db, args))
        .rejects.toMatchObject({ status: 503, code: 'BENEFIT_PAYROLL_INPUT_READ_CONFIG_INVALID' });
    }
  });

  it('forwards bounded identities only and pins the strict response shape', async () => {
    const port = await listen();
    process.env[ENV] = configFor(port);
    await expect(benefitPayrollInputs(db, args)).resolves.toEqual({ results: [row] });
    expect(captured).toHaveLength(1);
    expect(captured[0].url).toBe('/api/v1/holdings/acme/benefits/payroll-inputs');
    expect(captured[0].headers).toMatchObject({
      host: 'acme.example.com',
      origin: 'https://acme.example.com',
      'x-erpx-context-company': 'company-1',
      'x-erpx-benefits-engagement': 'engagement-1',
      'x-erpx-benefits-currency': 'THB',
      'x-erpx-benefits-period-start': '2026-01-01',
      'x-erpx-benefits-period-end': '2026-12-31',
    });
  });

  it('fails closed on an unavailable, malformed or widened reply', async () => {
    const port = await listen();
    process.env[ENV] = configFor(port);
    for (const value of [
      {},
      { inputs: [{ ...row, employer_cost_minor: '200' }] },
      { inputs: [row], extra: true },
    ]) {
      responder = () => ({ status: 200, value });
      await expect(benefitPayrollInputs(db, args))
        .rejects.toMatchObject({ status: 503, code: 'BENEFIT_PAYROLL_INPUT_READ_RESPONSE_INVALID' });
    }
    responder = () => ({ status: 503, value: {} });
    await expect(benefitPayrollInputs(db, args)).rejects.toMatchObject({ status: 503 });
    await expect(benefitPayrollInputs(db, { ...args, currency: 'thb' }))
      .rejects.toMatchObject({ status: 503, code: 'BENEFIT_PAYROLL_INPUT_READ_INVALID' });
    // Owner down: the listener is gone, so the transport fails closed.
    server!.closeAllConnections?.();
    await new Promise<void>(resolveClose => server!.close(() => resolveClose()));
    server = undefined;
    await expect(benefitPayrollInputs(db, args))
      .rejects.toMatchObject({ status: 503, code: 'BENEFIT_PAYROLL_INPUT_READ_UNAVAILABLE' });
  });
});

const SOURCE_SQL = "SELECT b.*,p.name plan_name FROM benefit_payroll_inputs b JOIN benefit_elections e ON e.id=b.election_id JOIN benefit_plans p ON p.id=e.plan_id WHERE b.engagement_id=? AND b.currency=? AND b.status='released' AND b.effective_from<=? AND (b.effective_to IS NULL OR b.effective_to>=?) ORDER BY b.id";
const EXECUTED_SQL = "SELECT b.id,p.name plan_name,b.employee_deduction_minor::bigint employee_deduction_minor,b.employer_cost_minor::bigint employer_cost_minor,b.source_election_version::bigint source_election_version FROM benefit_payroll_inputs b JOIN benefit_elections e ON e.id=b.election_id JOIN benefit_plans p ON p.id=e.plan_id WHERE b.engagement_id=$1 AND b.currency=$2 AND b.status='released' AND b.effective_from<=$3 AND (b.effective_to IS NULL OR b.effective_to>=$4) AND b.company_id=$5 ORDER BY b.id";
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

describe('native lane-32 SQL/result oracle and TS cutover', () => {
  it('pins the retired SQL, the executed SQL and the result shape hashes', () => {
    expect(sha(SOURCE_SQL)).toBe('eccc606856a063879e8afbe293297384cfa49889e602454d7a7c7b7bff62069b');
    expect(sha(EXECUTED_SQL)).toBe('9dafd1ee920459903800aa1d04ec59441353362188d25ee11db8b64cadd3eb10');
    expect(sha(JSON.stringify({ inputs: [row] }))).toBe('443cf036deecef00a14d38e6b2a7d4a9f90cd60e83ae15487fb3557e2491fd60');
    expect(EXECUTED_SQL).toContain('b.company_id=$5');
    expect(EXECUTED_SQL).not.toContain('b.*');
  });

  it('removes the retired SQL from every switched owner file', async () => {
    expect(existsSync(new URL('../../../modules/benefits/server/src/adapters/benefits-read-sql.ts', import.meta.url))).toBe(false);
    const files = [
      '../../../modules/benefits/server/src/adapters/payroll-owner-facts.ts',
      '../../../modules/benefits/server/src/adapters/payroll-source-facts.ts',
    ];
    for (const file of files) {
      const source = await readFile(new URL(file, import.meta.url), 'utf8');
      expect(source).not.toContain(SOURCE_SQL);
      expect(source).not.toContain('plan_name FROM benefit_payroll_inputs');
    }
    const owner = await readFile(
      new URL('../../../modules/benefits/server/src/adapters/payroll-owner-facts.ts', import.meta.url),
      'utf8',
    );
    expect(owner).toContain("from './native-lane-32/client'");
    expect(owner).not.toContain('.prepare(');
  });

  it('keeps the transport helpers module-private and pins the Rust successor', async () => {
    const client = await readFile(
      new URL('../../../modules/benefits/server/src/adapters/native-lane-32/client.ts', import.meta.url),
      'utf8',
    );
    for (const name of [
      'export const NATIVE_BENEFITS_LANE32_CONFIG',
      'export type NativeBenefitsLane32Config',
      'export type PayrollInputArgs',
      'export type PayrollInputRow',
      'export function nativeBenefitsLane32Configuration',
      'export function readBenefitPayrollInputsReply',
      'export function createBenefitPayrollInputsClient',
    ]) {
      expect(client).not.toContain(name);
    }
    expect(client).toContain('export async function benefitPayrollInputs');
    const postgres = await readFile(
      new URL('../../../modules/benefits/server/src/adapters/native_lane_32/postgres.rs', import.meta.url),
      'utf8',
    );
    expect(postgres).toContain('pub const SOURCE_SQL');
    expect(postgres).toContain(SOURCE_SQL);
    const domain = await readFile(
      new URL('../../../modules/benefits/server/src/adapters/native_lane_32/domain.rs', import.meta.url),
      'utf8',
    );
    expect(domain).toContain('pub struct PayrollInputsRequest');
    expect(domain).toContain('pub struct PayrollInputFact');
  });

  it('routes both live call sites through the native client with no local SQL', async () => {
    const read = vi.fn(async () => ({ results: [row] }));
    vi.resetModules();
    vi.doMock('../../../modules/benefits/server/src/adapters/native-lane-32/client', () => ({
      benefitPayrollInputs: read,
    }));
    try {
      const { payrollBenefitOwnerFacts } = await import(
        '../../../modules/benefits/server/src/adapters/payroll-owner-facts'
      );
      const { payrollBenefitSources } = await import(
        '../../../modules/benefits/server/src/adapters/payroll-source-facts'
      );
      const prepare = vi.fn();
      const dbMock = { prepare } as never;
      const expected = { engagementId: 'engagement-1', currency: 'THB', periodEnd: '2026-12-31', periodStart: '2026-01-01' };
      expect(await payrollBenefitOwnerFacts(dbMock).readCalculateItemBenefitInputs(
        'engagement-1', 'THB', '2026-12-31', '2026-01-01',
      )).toEqual({ results: [row] });
      expect(read).toHaveBeenCalledWith(dbMock, expected, undefined);
      expect(await payrollBenefitSources(dbMock).readSourceBlockersBenefits(
        'engagement-1', 'THB', '2026-12-31', '2026-01-01',
      )).toEqual({ results: [row] });
      expect(read).toHaveBeenCalledWith(dbMock, expected, undefined);
      expect(prepare).not.toHaveBeenCalled();
    } finally {
      vi.doUnmock('../../../modules/benefits/server/src/adapters/native-lane-32/client');
      vi.resetModules();
    }
  });
});
