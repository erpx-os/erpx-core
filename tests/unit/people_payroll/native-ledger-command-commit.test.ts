import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';

// Fakes for the runPpEffects descriptor-flush tests below. A fake database
// reproduces the driver batch contract: only statements prepared on that
// same database instance may batch, anything else is cross-db.
const ppFx = vi.hoisted(() => {
  const state = {
    order: [] as string[],
    failLabel: null as string | null,
    failError: null as Error | null,
  };
  const result = () => ({ results: [] as Array<Record<string, unknown>>, success: true, meta: { changes: 1, duration: 0 } });
  const maybeFail = (label: string) => {
    if (state.failLabel === label) throw state.failError ?? new Error(label);
  };
  function db(label: string) {
    const database = {
      label,
      prepare(sql: string) {
        const statement = {
          sql,
          database,
          args: [] as unknown[],
          bind(...args: unknown[]) { statement.args = args; return statement; },
          async run() { state.order.push(`run:${label}:${sql}`); maybeFail(sql); return result(); },
          async first() { return null; },
          async all() { return result(); },
          async raw() { return []; },
        };
        return statement;
      },
      async batch(statements: Array<{ sql?: unknown; database?: unknown }>) {
        if (statements.some((statement) => typeof statement.sql !== 'string' || statement.database !== database)) throw new Error('CROSS_DATABASE_TRANSACTION');
        state.order.push(`batch:${label}:${statements.map((statement) => String(statement.sql)).join(',')}`);
        return statements.map(() => result());
      },
      async exec() { return { count: 1, duration: 0 }; },
    };
    return database;
  }
  function lazy(label: string) {
    const descriptor = {
      bind() { return descriptor; },
      async run() { state.order.push(`lazy:${label}`); maybeFail(label); return result(); },
      async first() { await descriptor.run(); return null; },
      async all() { return descriptor.run(); },
      async raw() { return []; },
    };
    return descriptor;
  }
  function marker(label: string) {
    let context: { db?: { label: string }; companyId?: string; userId?: string; assignmentId?: string; key?: string; now?: number } | undefined;
    const descriptor = {
      __nativeWrite: true,
      kind: label,
      values: [] as unknown[],
      get context() { return context; },
      withContext(next: { db?: { label: string }; companyId?: string; userId?: string; assignmentId?: string; key?: string; now?: number }) { context = next; return descriptor; },
      bind() { return descriptor; },
      async run() { state.order.push(`marker:${label}@${context?.db?.label}:${context?.companyId}`); maybeFail(label); return result(); },
      async first() { await descriptor.run(); return null; },
      async all() { return descriptor.run(); },
      async raw() { return []; },
    };
    return descriptor;
  }
  return { state, result, db, lazy, marker };
});
vi.mock('server-only', () => ({}));
vi.mock('@erpx/identity-access-server/public/iam-store', () => ({
  iamMutationGuards: () => [],
}));
vi.mock('@erpx/identity-access-server/public/workflow-command-authority', () => ({
  createWorkflowCommandGuards: () => ({
    workflowWorkContextGuards: () => [],
    workflowAssignmentGuard: () => ppFx.lazy('assignment-guard'),
  }),
  workflowActiveContext: async () => null,
  workflowActiveGrant: async () => false,
}));
vi.mock('@erpx/workflow-server/public/command-assertions', () => ({ assertion: {} }));
vi.mock('@erpx/workflow-server/public/command-assertion-effects', () => ({
  clearWorkflowCommandAssertions: () => ({ run: async () => ppFx.result() }),
}));
vi.mock('@erpx/workflow-server/public/command-guards', () => ({
  workContextGuards: () => [],
  financialConstraintError: () => null,
}));
vi.mock('@erpx/workflow-server/public/command-policies', () => ({
  prepareOwnerCommandStatements: async (_db: unknown, _actor: unknown, _key: string, _operation: string, _input: unknown, _recordId: string, _version: number, effects: unknown) => effects,
}));
vi.mock('@erpx/workflow-server/public/commands', () => ({
  replayCommand: async () => null,
}));
vi.mock('@erpx/people-payroll-server/adapters/native-people-payroll-command', () => ({
  nativePpLedger: async () => undefined,
  nativePpWriteOf: () => null,
  withPpCallerUnit: (_db: unknown, _ledger: boolean, run: () => Promise<unknown>) => run(),
}));
import { runPpEffects } from '../../../modules/people-payroll/server/src/adapters/native-people-payroll-effects';

const src = (relative: string): string =>
  readFileSync(new URL(relative, import.meta.url), 'utf8');

const adapter = (name: string): string =>
  src(`../../../modules/people-payroll/server/src/adapters/${name}.ts`);

const commit = adapter('native-people-payroll-commit');
const effectsRunner = adapter('native-people-payroll-effects');
const transport = adapter('native-people-payroll-command');
const sql = src('../../../modules/people-payroll/server/src/adapters/native_command_sql.rs');
const domain = src('../../../modules/people-payroll/server/src/domain/native_command.rs');
const composition = src('../../../platform/composition/src/people_payroll_axum_wave4.rs');
const ingress = src('../../../modules/people-payroll/server/src/adapters/native_command_http.rs');

/** The nine reachable adapters that invoked executeCommand at the base SHA. */
const writers = [
  'spending-templates',
  'final-pay-cancellation',
  'payroll-statutory',
  'expense-command-port',
  'payroll-payslips',
  'payroll-remittance',
  'project-worker-startup-binding',
  'people-placement-batch',
  'people-handoffs',
];

const index = (source: string, pattern: RegExp): number => {
  const at = source.search(pattern);
  if (at < 0) throw new Error(`missing ${pattern}`);
  return at;
};

describe('native people-payroll caller ledger commit', () => {
  it('removes every reachable TypeScript executeCommand writer', () => {
    for (const name of writers) {
      const source = adapter(name);
      expect(source, name).not.toMatch(/\bexecuteCommand\s*\(/);
      expect(source, name).toMatch(/nativePpLedgerCommit\(/);
      expect(source, name).toMatch(/native-people-payroll-commit/);
    }
    // This site was already native at the base SHA; only its stale doc
    // comment referenced executeCommand, and that reference is now gone.
    expect(adapter('payroll-readiness')).not.toMatch(/executeCommand/);
    expect(adapter('payroll-readiness')).toContain('nativeCommit(database, ...args)');
    expect(commit).not.toMatch(/\bexecuteCommand\s*\(/);
    expect(commit).toMatch(/import \{ replayCommand \} from '@erpx\/workflow-server\/public\/commands'/);
  });

  it('keeps replay, caller guards and effect order ahead of the native ledger write', () => {
    const ledger = commit.slice(index(commit, /export async function nativePpLedgerCommit/));
    expect(ledger).toContain('replayCommand<Result>(database, actor, key, operation, recordId, input)');
    for (const field of [
      'actor: actor.userId',
      'assignment: actor.assignmentId',
      'role: actor.role',
      'authority: actor.authority',
      'company: actor.companyId',
      'branch: actor.branchId',
      'department: actor.departmentId',
      'operation,',
      'recordId,',
      'input,',
    ]) expect(ledger).toContain(field);

    const guards = index(ledger, /workContextGuards\(unit, actor, key\)/);
    const iam = index(ledger, /iamMutationGuards\(unit, actor, key\)/);
    const assignment = index(ledger, /workflowAssignmentGuard\(unit, actor, key\)/);
    const effects = index(ledger, /\.\.\.prepared/);
    const boundary = index(ledger, /\.\.\.\(boundary\?\.after \?\? \[\]\)/);
    const post = index(ledger, /nativePpLedger\(/);
    const clear = index(ledger, /clearWorkflowCommandAssertions\(database, key\)\.run\(\)/);
    expect(guards).toBeLessThan(iam);
    expect(iam).toBeLessThan(assignment);
    expect(assignment).toBeLessThan(effects);
    expect(effects).toBeLessThan(boundary);
    expect(boundary).toBeLessThan(post);
    expect(post).toBeLessThan(clear);
    expect(ledger).toMatch(/boundary\?\.observe\?\.\(results\)/);
  });

  it('defers decision-evidence effects until after the receipt on one pooled transaction', () => {
    const ledger = commit.slice(index(commit, /export async function nativePpLedgerCommit/));
    const post = index(ledger, /nativePpLedger\(/);
    const deferred = index(ledger, /runPpEffects\(unit, actor, deferred\)/);
    expect(post).toBeLessThan(deferred);
    expect(ledger).toContain('prepared.filter(isDecisionEvidence)');
    expect(ledger).toContain('!isDecisionEvidence(effect)');
    expect(commit).toContain('wf_native_payroll_statutory_decision_effects_17');
    expect(commit).toContain('async function withPpUnit');
    expect(commit).toContain('database.transaction(unit => run(unit))');
    expect(commit).toContain('isOwnedTransactionDatabase(database)');
    expect(commit).toContain('isTransactionalSqlDatabase(database)');
  });

  it('runs native writes, SQL-less statements and batched SQL in order', () => {
    // `b1073fd7f` replaced the Workflow `resolveNativeEffects` pass with the
    // owner-local `__nativeWrite` descriptor, so the ordering oracle now pins
    // that descriptor instead of the removed helper.
    expect(effectsRunner).toContain('async function runPpEffects');
    expect(effectsRunner).toMatch(/\(candidate\.__nativeWrite === true \|\| candidate\.__nativeGuard === true\) && typeof candidate\.withContext === 'function'/);
    expect(effectsRunner).toMatch(/companyId: actor\.companyId/);
    expect(effectsRunner).toMatch(/await candidate\.withContext\(\{ now: Date\.now\(\), db: database, companyId: actor\.companyId, userId: actor\.userId, assignmentId: actor\.assignmentId,/);
    expect(effectsRunner).toContain('...(key === undefined ? {} : { key })');
    expect(effectsRunner).toMatch(/typeof candidate\.run === 'function' && typeof candidate\.sql !== 'string'/);
    expect(effectsRunner).toMatch(/const batch = pending\.splice\(0\)\.map\(rebind\);/);
    expect(effectsRunner).toMatch(/await database\.batch\(batch\)/);
    expect(effectsRunner).not.toMatch(/Promise\.all/);
  });

  it('posts only the bounded caller envelope and fails closed without config', () => {
    const ledger = commit.slice(index(commit, /export async function nativePpLedgerCommit/));
    // The receipt kind moved onto the ledger transport; the commit only names
    // the caller-scoped envelope.
    expect(transport).toMatch(/kind: 'pp_command_receipt'/);
    const envelope = ledger.slice(index(ledger, /nativePpLedger\(/));
    for (const field of [
      '{ operation, recordId, requestHash, result, authority }',
      'operation, recordId, requestHash,',
      'JSON.stringify(result)',
      'JSON.stringify(authority)',
      'String(version)',
    ]) expect(envelope).toContain(field);
    expect(transport).toMatch(/\^\[0-9a-f\]\{64\}\$/);
    expect(ledger).toMatch(/\^\[a-zA-Z0-9:_.\-\]\{8,180\}\$/);
    expect(ledger).toMatch(/new ApiError\(error\.status, error\.code, error\.message\)/);
    expect(transport).toMatch(/ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG/);
    expect(transport).toMatch(/NATIVE_PEOPLE_PAYROLL_UNAVAILABLE/);
    expect(transport).toMatch(/pp-native:/);
    expect(ledger).toMatch(/\b40001\b.*\b40P01\b/);
  });

  it('admits one ledger-only kind with harmless no-op SQL', () => {
    expect(sql).toMatch(/kind: "pp_command_receipt"/);
    expect(sql).toMatch(/SELECT 1 WHERE \$1\|\|\$2\|\|\$3\|\|\$4\|\|\$5\|\|\$6\|\|\$7\|\|\$8<>''/);
    expect(sql).toMatch(/bind_count: 8/);
    // `93fac74a6` admitted one further owner command kind; the Rust lock test
    // in the same file owns the current count.
    expect(sql).toMatch(/assert_eq!\(statement_count\(\), 290\)/);
    expect(sql).toMatch(/ledger_only_receipt_kind_is_admitted_without_business_sql/);
    // The existing ingress already routes this kind; no new mount is required.
    expect(ingress).toContain('/people-payroll/native-command');
    expect(ingress).toMatch(/statement\(&command\.kind\)\.is_none\(\)/);
  });

  it('writes the caller receipt, audit and outbox in the composition ledger', () => {
    for (const table of ['command_receipts', 'audit_events', 'outbox_events'])
      expect(composition).toContain(`INSERT INTO ${table}`);
    expect(composition).toMatch(/Receipt::from_command/);
    for (const field of [
      'pub operation: Option<String>',
      'pub record_id: Option<String>',
      'pub request_hash: Option<String>',
      'pub result: Option<Value>',
      'pub authority: Option<Value>',
    ]) expect(domain).toContain(field);
    expect(composition).toMatch(/ON CONFLICT\(command_id\) DO UPDATE SET command_id=excluded\.command_id RETURNING request_hash/);
    expect(composition).toMatch(/stored != receipt\.request_hash/);
    expect(composition).toMatch(/IDEMPOTENCY_CONFLICT/);
    expect(composition).toMatch(/PeoplePayrollNativeBackend/);
    expect(composition).toMatch(/people_payroll_native_router_for_targets/);
  });
});

describe('runPpEffects descriptor flush (workforce lock sites)', () => {
  const actor = { companyId: 'acme-co' };
  const reset = () => {
    ppFx.state.order.length = 0;
    ppFx.state.failLabel = null;
    ppFx.state.failError = null;
  };

  it('runs descriptors via run() in order, flushing real statements around them', async () => {
    reset();
    const caller = ppFx.db('caller');
    const results = await runPpEffects(caller as never, actor, [
      caller.prepare('sql-a'),
      ppFx.marker('pp-lock'),
      ppFx.lazy('lazy-1'),
      caller.prepare('sql-b'),
      Promise.resolve(ppFx.lazy('thenable-lazy')),
    ]);
    expect(ppFx.state.order).toEqual([
      'batch:caller:sql-a',
      'marker:pp-lock@caller:acme-co',
      'lazy:lazy-1',
      'batch:caller:sql-b',
      'lazy:thenable-lazy',
    ]);
    expect(results).toHaveLength(2);
  });

  it('rebinds a real statement prepared on another database onto the caller unit', async () => {
    reset();
    const caller = ppFx.db('caller');
    const foreign = ppFx.db('foreign');
    await runPpEffects(caller as never, actor, [
      foreign.prepare('foreign-sql'),
      ppFx.lazy('after-foreign'),
    ]);
    expect(ppFx.state.order).toEqual(['batch:caller:foreign-sql', 'lazy:after-foreign']);
  });

  it('propagates descriptor failures unchanged', async () => {
    reset();
    const caller = ppFx.db('caller');
    ppFx.state.failLabel = 'lazy-1';
    ppFx.state.failError = new Error('BOOM_UNMAPPED');
    await expect(runPpEffects(caller as never, actor, [
      caller.prepare('sql-a'),
      ppFx.lazy('lazy-1'),
    ])).rejects.toThrow('BOOM_UNMAPPED');
    expect(ppFx.state.order).toEqual(['batch:caller:sql-a', 'lazy:lazy-1']);
  });

  it('injects the full actor and key into marked descriptors', async () => {
    reset();
    const caller = ppFx.db('caller');
    const fullActor = { companyId: 'acme-co', userId: 'user-1', assignmentId: 'assignment-1' };
    const marker = ppFx.marker('pp-lock');
    await runPpEffects(caller as never, fullActor, [marker], 'cmd-key-1');
    expect(marker.context).toMatchObject({ companyId: 'acme-co', userId: 'user-1', assignmentId: 'assignment-1', key: 'cmd-key-1' });
    expect(marker.context?.db).toBe(caller);
    expect(typeof marker.context?.now).toBe('number');
    expect(ppFx.state.order).toEqual(['marker:pp-lock@caller:acme-co']);
  });

  it('forwards no fabricated actor fields for a company-only actor', async () => {
    reset();
    const caller = ppFx.db('caller');
    const marker = ppFx.marker('pp-lock');
    await runPpEffects(caller as never, actor, [marker]);
    expect(marker.context?.companyId).toBe('acme-co');
    expect(marker.context?.db).toBe(caller);
    expect(marker.context?.userId).toBeUndefined();
    expect(marker.context?.assignmentId).toBeUndefined();
    expect(marker.context?.key).toBeUndefined();
    expect('key' in (marker.context ?? {})).toBe(false);
  });

  it('workforce purchases route lock families through runPpEffects, not database.batch', () => {
    const workforce = adapter('workforce-purchases');
    expect(workforce).toContain('runPpEffects(database,actor,[locks[0]');
    expect(workforce).toContain('runPpEffects(database,{companyId:""},[locks[0]');
    expect(workforce).not.toContain('database.batch([locks[0]');
  });

  it('hire-handoff pay-group leases resolve native descriptors through runPpEffects, not database.batch', () => {
    const handoff = adapter('hire-handoff-pay-group');
    expect(handoff).toContain("import {runPpEffects} from './native-people-payroll-effects';");
    expect(handoff).toContain('runPpEffects(database,{companyId},[nativePpLock(PP_LOCK_HIRE_COMMAND_RECEIPTS_SRE,[]),nativeTalentStatement(database,"talent_rd_owner_source_locks",[]),...talentHirePeopleSourceReadLocks(database)])');
    expect(handoff).toContain('runPpEffects(database,{companyId},purchase.slice(1))');
    expect(handoff).not.toContain('database.batch([nativePpLock');
    expect(handoff).not.toContain('database.batch(purchase.slice(1))');
    expect(handoff).not.toContain('database.batch(');
    const order = [
      'await lockPackageSettlementSources(database);',
      'runPpEffects(database,{companyId},[nativePpLock(PP_LOCK_HIRE_COMMAND_RECEIPTS_SRE,[]),nativeTalentStatement(database,"talent_rd_owner_source_locks",[]),...talentHirePeopleSourceReadLocks(database)])',
      'await lockQueuedCommandAuthority(database);',
      'await lockScheduledFeatureSources(database);',
      'runPpEffects(database,{companyId},purchase.slice(1))',
    ].map((needle) => handoff.indexOf(needle));
    expect(order.every((at) => at >= 0)).toBe(true);
    expect(order).toEqual([...order].sort((a, b) => a - b));
  });
});
