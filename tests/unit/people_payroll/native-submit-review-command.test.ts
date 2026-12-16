import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest';
vi.mock('server-only', () => ({}));
import {
  nativePpCommand,
  nativePpStatement,
  nativePpWriteOf,
} from '../../../modules/people-payroll/server/src/adapters/native-people-payroll-command';
import { ppReadConfig, startNativeTransport, wireRequests, type NativeTransport } from '../../support/native-transport/server';
import { readFileSync } from 'node:fs';

const actor = {
  userId: 'user-1',
  holdingId: 'holding-1',
  holdingSlug: 'acme',
  companyId: 'company-1',
  assignmentId: 'assignment-1',
  role: 'payroll_preparer',
  authority: { revision: 3, assignmentVersion: 2 },
  iam: { permissions: ['payroll.prepare'] },
} as any;

const fingerprint = 'a'.repeat(64);
const result = { id: 'run-1', status: 'in_review', version: 4, submittedBy: 'user-1', inputDigest: 'digest' };
const authority = { role: 'payroll_preparer', assignmentId: 'assignment-1', companyId: 'company-1' };

describe('native submit-review command envelope', () => {
  const envKey = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
  const holdings = [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'holding-1', companyId: 'company-1' }];
  let server: NativeTransport;

  beforeEach(async () => {
    server = await startNativeTransport();
    process.env[envKey] = ppReadConfig(server, holdings);
    server.enqueueJson({ data: { kind: 'pp_payroll_readiness_stmt_1', rows: 1 } });
  });

  afterEach(async () => {
    delete process.env[envKey];
    await server.close();
  });

  it('posts the workflow receipt fields with the allow-listed statement', async () => {
    await nativePpCommand(actor, 'pp_payroll_readiness_stmt_1', ['user-1', 'digest', 1, 2, 'run-1', 'company-1', 3], 'review-key-1', 99, {
      operation: 'people.payroll.submit-review',
      recordId: 'run-1',
      requestHash: fingerprint,
      result,
      authority,
    });
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0]!;
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/people-payroll/native-command`);
    expect(init.headers['idempotency-key']).toBe('review-key-1');
    expect(init.headers['x-erpx-context-user']).toBe('user-1');
    expect(server.requests[0]?.headers.host).toBe('acme.example.test');
    const body = JSON.parse(init.body);
    expect(body.kind).toBe('pp_payroll_readiness_stmt_1');
    expect(body.operation).toBe('people.payroll.submit-review');
    expect(body.recordId).toBe('run-1');
    expect(body.requestHash).toBe(fingerprint);
    expect(body.result).toEqual(result);
    expect(body.authority).toEqual(authority);
  });

  it('fails closed on an invalid request hash without a request', async () => {
    await expect(nativePpCommand(actor, 'pp_payroll_readiness_stmt_1', ['x'], 'review-key-2', 1, {
      operation: 'people.payroll.submit-review',
      recordId: 'run-1',
      requestHash: 'not-a-digest',
      result,
      authority,
    })).rejects.toMatchObject({ code: 'NATIVE_PEOPLE_PAYROLL_UNAVAILABLE' });
    expect(server.requests).toHaveLength(0);
  });

  it('marks only owner-native writes inside a prepared effect list', () => {
    expect(nativePpWriteOf(nativePpStatement('pp_payroll_readiness_stmt_1').bind('user-1', 1))).toEqual({
      kind: 'pp_payroll_readiness_stmt_1',
      values: ['user-1', 1],
    });
    expect(nativePpWriteOf({ run: async () => ({}) })).toBeNull();
  });

  it('keeps the caller-unit guards and removes the TS writer wiring', () => {
    const source = readFileSync(
      new URL('../../../modules/people-payroll/server/src/adapters/payroll-readiness.ts', import.meta.url),
      'utf8',
    );
    expect(source).not.toContain('executeCommand(');
    expect(source).toContain('nativePpCommand(');
    expect(source).toContain('workContextGuards(database,actor,key)');
    expect(source).toContain('iamMutationGuards(database,actor,key)');
    expect(source).toContain('workflowAssignmentGuard(database,actor,key)');
    expect(source).toContain('prepareOwnerCommandStatements(database,actor,key,operation,input,id,_version,effects)');
    expect(source).toContain("nativePpStatement('pp_payroll_readiness_stmt_1')");
    expect(source).toContain('requestHash');
  });

  it('keeps every other-liability remittance guard on the caller unit', () => {
    const source = readFileSync(
      new URL('../../../modules/people-payroll/server/src/adapters/payroll-other-remittance.ts', import.meta.url),
      'utf8',
    );
    expect(source).not.toContain('executeCommand(');
    expect(source).toContain('nativePpCommand(');
    expect(source).toContain("nativePpStatement('pp_payroll_other_remittance_stmt_1')");
    expect(source).toContain('payroll.liability.remit');
    expect(source).toContain('workContextGuards(database,actor,key)');
    expect(source).toContain('iamMutationGuards(database,actor,key)');
    expect(source).toContain('workflowAssignmentGuard(database,actor,key)');
    expect(source).toContain('prepareOwnerCommandStatements(database,actor,key,operation,input,id,version,effects)');
    expect(source).toContain('requestHash');
    expect(source).toContain('retainPayrollOtherRemittance(database,actor,runId,input,key,plan)');
  });

  it('keeps the evaluation-AI queue commit on one allow-listed native write', () => {
    const source = readFileSync(
      new URL('../../../modules/people-payroll/server/src/adapters/people-evaluation-ai.ts', import.meta.url),
      'utf8',
    );
    expect(source).not.toContain('executeCommand');
    expect(source).toContain('nativePpCommand(');
    expect(source).toContain("nativePpStatement('pp_people_evaluation_ai_stmt_1')");
    expect(source).not.toContain('commit:(...args)=>executeCommand');
    expect(source).toContain('commit:(...args)=>nativeCommit(database,...args)');
    expect(source).toContain('workContextGuards(database,actor,key)');
    expect(source).toContain('iamMutationGuards(database,actor,key)');
    expect(source).toContain('workflowAssignmentGuard(database,actor,key)');
    expect(source).toContain('aiSnapshotGuard');
    expect(source).toContain('requestHash');
  });
});
