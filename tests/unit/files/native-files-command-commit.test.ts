import { readFileSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import { fileURLToPath } from 'node:url';
import { afterAll, beforeAll, describe, it, expect } from 'vitest';
import { nativeFilesGuard, nativeFilesRead, nativeFilesReadAll, nativeWrite } from '../../../modules/files/server/src/adapters/native-files-command';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  FILES_LOCK_MARKETING_CREATIVE_SOURCES,
  FILES_LOCK_MARKETING_PUBLICATION_SHARE,
  FILES_LOCK_MESSAGING_SETTLEMENT_SOURCES,
  FILES_LOCK_PRIVATE_READ_SOURCES,
  FILES_LOCK_RECORD_VERSION_SOURCES,
  FILES_LOCK_SOCIAL_AGENT_IMAGE_SOURCES,
  FILES_LOCK_TASK_PRIVATE_SOURCES,
  nativeFilesLock,
  nativeFilesLockContract,
} from '../../../modules/files/server/src/adapters/native-files-lock';

const src = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8');

const writer = src('../../../modules/files/server/src/adapters/document-derivatives.ts');
const commit = src('../../../modules/files/server/src/adapters/native-files-commit.ts');
const transport = src('../../../modules/files/server/src/adapters/native-files-command.ts');
const input = src('../../../modules/files/server/src/application/files_wave1b.rs');
const registry = src('../../../modules/files/server/src/domain/files_wave1b.rs');
const route = src('../../../modules/files/server/src/adapters/files_wave1b_http.rs');
const composition = src('../../../platform/composition/src/files_wave1b.rs');

const index = (source: string, pattern: RegExp): number => {
  const at = source.search(pattern);
  if (at < 0) throw new Error(`missing ${pattern}`);
  return at;
};

describe('native Files document commit ledger', () => {
  it('removes the reachable TypeScript executeCommand writer', () => {
    expect(writer).not.toMatch(/executeCommand/);
    expect(writer).toMatch(/import \{replayCommand\} from '@erpx\/workflow-server\/public\/commands'/);
    expect(writer).toMatch(/commit:\(\.\.\.args\)=>nativeFilesCommandCommit\(db,\.\.\.args\)/);
    // Authority/source/allowed logic from People Payroll is untouched.
    expect(writer).toMatch(/authority:id=>expenseAuthoritySnapshot/);
    expect(writer).toMatch(/source:\(\.\.\.args\)=>expenseAiSource/);
    expect(writer).toMatch(/allowed:\(\.\.\.args\)=>expenseAiAllowed/);
  });

  it('keeps replay and caller guards ahead of the native ledger write', () => {
    expect(commit).not.toMatch(/import \{[^}]*executeCommand[^}]*\} from '@erpx\/workflow-server\/public\/commands'/);
    expect(commit).not.toMatch(/\bexecuteCommand\s*\(/);
    expect(commit).toMatch(/replayCommand<Result>\(db, actor, key, operation, recordId, input\)/);
    for (const field of [
      'actor: actor.userId',
      'assignment: actor.assignmentId',
      'company: actor.companyId',
      'operation,',
      'recordId,',
      'input,',
    ]) expect(commit).toContain(field);

    const guards = index(commit, /workContextGuards\(db, actor, key\)/);
    const iam = index(commit, /iamMutationGuards\(db, actor, key\)/);
    const assignment = index(commit, /workflowAssignmentGuard\(db, actor, key\)/);
    const effects = index(commit, /\.\.\.effects/);
    const receipt = index(commit, /filesNativeCommandReceipt\(/);
    const clear = index(commit, /clearWorkflowCommandAssertions\(db, key\)\.run\(\)/);
    expect(guards).toBeLessThan(iam);
    expect(iam).toBeLessThan(assignment);
    expect(assignment).toBeLessThan(effects);
    expect(effects).toBeLessThan(receipt);
    expect(receipt).toBeLessThan(clear);
  });

  it('posts the ledger-only kind with the eight receipt facts and caller envelope', () => {
    expect(commit).toContain("'files_command_receipt'");
    expect(commit).toMatch(/\[operation, recordId, requestHash, JSON\.stringify\(result\), JSON\.stringify\(authority\), String\(version\), actor\.userId, key\]/);
    expect(commit).toMatch(/\{ operation, recordId, requestHash, result: result as Record<string, unknown>, authority \}/);
    expect(transport).toContain('filesNativeCommandReceipt');
    for (const header of [
      "'x-erpx-context-company': actor.companyId",
      "'x-erpx-context-user': actor.userId",
      "'x-erpx-context-assignment': actor.assignmentId",
    ]) expect(transport).toContain(header);
    for (const field of [
      'operation: receipt.operation',
      'recordId: receipt.recordId',
      'requestHash: receipt.requestHash',
      'result: receipt.result',
      'authority: receipt.authority',
    ]) expect(transport).toContain(field);
    // No TypeScript writer fallback: configuration failure fails closed.
    expect(transport).toMatch(/ERPX_NATIVE_FILES_CONFIG/);
    expect(transport).toMatch(/NATIVE_FILES_UNAVAILABLE/);
  });

  it('admits a bounded envelope before any owner I/O', () => {
    expect(input).toMatch(/pub operation: Option<String>/);
    expect(input).toMatch(/pub record_id: Option<String>/);
    expect(input).toMatch(/pub request_hash: Option<String>/);
    expect(input).toMatch(/pub result: Option<Value>/);
    expect(input).toMatch(/pub authority: Option<Value>/);
    expect(input).toMatch(/pub fn has_envelope/);
    expect(input).toMatch(/pub fn envelope/);
    expect(input).toMatch(/value\.len\(\) <= 180/);
    expect(input).toMatch(/value\.len\(\) <= 200/);
    expect(input).toMatch(/value\.len\(\) == 64/);
    expect(input).toMatch(/64 \* 1024/);
    expect(input).toMatch(/16 \* 1024/);
    expect(index(input, /if input\.has_envelope\(\)/)).toBeLessThan(index(input, /if input\.now <= 0/));
    expect(route).toMatch(/const BODY_LIMIT: usize = 256 \* 1024/);
    expect(route).toMatch(/validate\(&input\)\?/);
  });

  it('registers the harmless ledger-only kind with eight binds', () => {
    expect(registry).toMatch(/pub const COMMAND_RECEIPT_KIND: &str = "files_command_receipt"/);
    expect(registry).toMatch(/SELECT \$1::text AS operation,\$2::text AS record_id,\$3::text AS request_hash,\$4::text AS result,\$5::text AS authority,\$6::text AS version,\$7::text AS actor,\$8::text AS key/);
    expect(index(registry, /COMMAND_RECEIPT_KIND,\n\];/)).toBeGreaterThan(0);
    expect(registry).toMatch(/COMMAND_RECEIPT_KIND => SQL_COMMAND_RECEIPT/);
    // The kind gate now admits read and guard kinds in addition to the
    // registry kinds; this pins the exact current signature.
    expect(registry).toMatch(/pub fn supported\(kind: &str\) -> bool \{ is_read\(kind\) \|\| is_guard\(kind\) \|\| KINDS\.contains\(&kind\) \}/);
  });

  it('writes the caller receipt, audit and outbox in the native unit', () => {
    expect(composition).toMatch(/async fn ledger_envelope\(/);
    expect(composition).toMatch(/ledger_envelope\(connection, &caller, receipt, &key, input\.now, outcome\.rows\)/);
    expect(composition).toMatch(/INSERT INTO command_receipts/);
    expect(composition).toMatch(/INSERT INTO audit_events/);
    expect(composition).toMatch(/INSERT INTO outbox_events/);
    expect(composition).toMatch(/HeaderName::from_static\("x-erpx-context-user"\)/);
    expect(composition).toMatch(/HeaderName::from_static\("x-erpx-context-assignment"\)/);
    expect(composition).toMatch(/if input\.has_envelope\(\)/);
    expect(composition).toMatch(/if let Some\(receipt\) = &write_envelope/);
  });
});

const lockPlans = JSON.parse(src('../../../modules/files/server/src/adapters/files-lock-plans.json')) as Record<string, string>;
const fakeDb = () => {
  const prepared: string[] = [];
  const bound: unknown[][] = [];
  const db = {
    prepare(sql: string) {
      prepared.push(sql);
      return {
        bind(...values: unknown[]) { bound.push(values); return this; },
      };
    },
  };
  return { db: db as never, prepared, bound };
};

describe('native Files lock registry bridge', () => {
  it('maps every closed kind to its exact owner statement and bind arity', () => {
    const expected: Array<[string, string, unknown[]]> = [
      [FILES_LOCK_MARKETING_CREATIVE_SOURCES, 'LOCK TABLE attachment_publications,attachment_links,attachment_sets,attachments IN SHARE MODE', []],
      [FILES_LOCK_MARKETING_PUBLICATION_SHARE, 'SELECT id FROM attachment_publications WHERE id=? AND company_id=? FOR SHARE', ['publication-1', 'company-1']],
      [FILES_LOCK_MESSAGING_SETTLEMENT_SOURCES, 'LOCK TABLE attachment_links,attachment_sets,attachments,attachment_events,upload_intents,attachment_scan_attempts IN SHARE MODE', []],
      [FILES_LOCK_PRIVATE_READ_SOURCES, 'LOCK TABLE attachment_links,attachment_sets,attachments,upload_intents,attachment_scan_attempts IN SHARE ROW EXCLUSIVE MODE', []],
      [FILES_LOCK_RECORD_VERSION_SOURCES, 'LOCK TABLE attachment_sets,attachment_events,command_receipts IN SHARE MODE', []],
      [FILES_LOCK_SOCIAL_AGENT_IMAGE_SOURCES, 'LOCK TABLE attachments,upload_intents,attachment_scan_attempts IN SHARE ROW EXCLUSIVE MODE', []],
      [FILES_LOCK_TASK_PRIVATE_SOURCES, 'LOCK TABLE attachment_links,attachment_sets,attachments IN SHARE MODE', []],
    ];
    for (const [kind, sql, values] of expected) {
      expect(lockPlans[kind]).toBe(sql);
      const { db, prepared, bound } = fakeDb();
      nativeFilesLock(kind, db, values);
      expect(prepared).toEqual([sql]);
      expect(bound).toEqual([values]);
    }
    expect(Object.keys(lockPlans).sort()).toEqual(expected.map(([kind]) => kind).sort());
  });

  it('keeps the synchronous batch contract and fails closed', () => {
    const { db, prepared } = fakeDb();
    const batch = nativeFilesLockContract(FILES_LOCK_PRIVATE_READ_SOURCES, db);
    expect(batch).toHaveLength(1);
    expect(prepared).toEqual([lockPlans[FILES_LOCK_PRIVATE_READ_SOURCES]]);
    expect(() => nativeFilesLock('SELECT 1', db)).toThrowError(/native Files lock plan is unavailable/);
    expect(() => nativeFilesLock('files_lock_unknown', db)).toThrowError(/native Files lock plan is unavailable/);
    expect(() => nativeFilesLock(FILES_LOCK_MARKETING_PUBLICATION_SHARE, db, ['only-one'])).toThrowError(/native Files lock plan is unavailable/);
    expect(() => nativeFilesLockContract(FILES_LOCK_MARKETING_CREATIVE_SOURCES, db, ['extra'])).toThrowError(/native Files lock plan is unavailable/);
  });

  it('keeps every fixed caller on a closed kind in caller-unit order', () => {
    const cases: Array<[string, string[]]> = [
      ['marketing-creative.ts', ['nativeFilesLock(FILES_LOCK_MARKETING_PUBLICATION_SHARE,db,[publicationId,companyId])', 'nativeFilesLockContract(FILES_LOCK_MARKETING_CREATIVE_SOURCES,db)']],
      ['messaging-file-settlements.ts', ['nativeFilesLock(FILES_LOCK_MESSAGING_SETTLEMENT_SOURCES,database)']],
      ['private-attachment-reads.ts', ['nativeFilesLock(FILES_LOCK_PRIVATE_READ_SOURCES,database)']],
      ['record-version-receipts.ts', ['nativeFilesLockContract(FILES_LOCK_RECORD_VERSION_SOURCES,database)']],
      ['social-agent-image-sources.ts', ['nativeFilesLock(FILES_LOCK_SOCIAL_AGENT_IMAGE_SOURCES,database)']],
    ];
    for (const [file, needles] of cases) {
      const source = src(`../../../modules/files/server/src/adapters/${file}`);
      for (const needle of needles) expect(source).toContain(needle);
      expect(source).not.toContain('LOCK TABLE');
      expect(source).not.toContain("database.prepare('LOCK TABLE");
    }
    const marketing = src('../../../modules/files/server/src/adapters/marketing-creative.ts');
    expect(marketing.indexOf('nativeFilesLock(FILES_LOCK_MARKETING_PUBLICATION_SHARE')).toBeLessThan(marketing.indexOf('nativeFilesGuard(\'files_guard_marketing_media\''));
  });
});

describe('native Files orphan-reference and beta-storage reads', () => {
  const registry = src('../../../modules/files/server/src/domain/files_wave1b.rs');

  it('moves the enumerated orphan table/column probe into one exact native kind', () => {
    const orphan = src('../../../modules/files/server/src/adapters/attachments/orphan-preservation.ts');
    expect(orphan).toContain("nativeFilesReadAll<{key:string;rows:number}>('RD_FILES_ORPHAN_REFERENCE',[table,column,JSON.stringify(keys)],db)");
    expect(orphan).not.toContain('strpos(');
    expect(orphan).not.toContain('db.prepare');
    expect(orphan).not.toContain('${table}');
    expect(registry).toContain('pub const RD_FILES_ORPHAN_REFERENCE');
    expect(registry).toContain('pub fn orphan_reference_sql');
    expect(registry).toContain('SELECT candidate.key,COUNT(*)::int rows FROM \\"{table}\\" source JOIN jsonb_array_elements_text($1::jsonb) candidate(key) ON strpos(source.\\"{column}\\"::text,candidate.key)>0 GROUP BY candidate.key');
  });

  it('moves the fixed Manage ERPX storage summary into one six-bind native kind', () => {
    const beta = src('../../../modules/files/server/src/adapters/beta-management-facts.ts');
    expect(beta).toContain("nativeFilesRead<{bytes:number}>('RD_FILES_BETA_MANAGEMENT_STORAGE'");
    expect(beta).not.toMatch(/prepare\(|\.bind\(|SELECT /);
    expect(registry).toContain('pub const RD_FILES_BETA_MANAGEMENT_STORAGE');
    expect(registry).toContain('finance_expenses');
    expect(registry).toContain('expense_payment_drafts');
    expect(registry).toContain('leave_requests');
    expect(registry).toContain('staff_tasks');
    expect(registry).toContain('social_post_drafts');
  });

  it('uses the published Identity Access actor-scope helper at both private readers', () => {
    for (const file of ['employee-evidence-read.ts', 'hospitality-attachment-read.ts']) {
      const source = src(`../../../modules/files/server/src/adapters/${file}`);
      expect(source).toContain("import {identityAccessWorkforceActorScope} from '@erpx/identity-access-server/public/record-source-authority'");
      expect(source).toContain('initiallyCurrent=!!await (await identityAccessWorkforceActorScope(database,actor)).first()');
      expect(source).not.toContain('workforceActorScopeSql');
      expect(source).not.toContain('currentAssignmentReadScope');
    }
  });
});

describe('native Files guard actor forwarding', () => {
  const captured: Array<{ url: string; headers: Record<string, string | string[] | undefined>; body: string }> = [];
  let server: Server;
  let previous: string | undefined;
  let planBody: unknown = { data: { statements: [{ sql: 'SELECT 1', values: [] }] } };
  let batchCalls = 0;

  const fakeDb = (): SqlDatabase =>
    ({
      prepare() {
        const statement = {
          bind() {
            return statement;
          },
          all: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
          first: async () => null,
          run: async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }),
        };
        return statement;
      },
      batch: async (statements: unknown[]) => {
        batchCalls += 1;
        return statements.map(() => ({ results: [{ id: 'db-row' }], success: true, meta: { changes: 1, duration: 0 } }));
      },
    }) as never;

  beforeAll(async () => {
    server = createServer((request, response) => {
      const chunks: Buffer[] = [];
      request.on('data', (chunk: Buffer) => chunks.push(chunk));
      request.on('end', () => {
        captured.push({
          url: request.url ?? '',
          headers: request.headers,
          body: Buffer.concat(chunks).toString('utf8'),
        });
        response.setHeader('content-type', 'application/json');
        if ((request.url ?? '').endsWith('/files/command-plan')) {
          response.end(JSON.stringify(planBody));
        } else {
          response.end(JSON.stringify({ data: { rows: 1 } }));
        }
      });
    });
    await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
    const address = server.address();
    if (!address || typeof address === 'string') throw new Error('stub server address unavailable');
    previous = process.env.ERPX_NATIVE_FILES_CONFIG;
    process.env.ERPX_NATIVE_FILES_CONFIG = JSON.stringify({
      privateBaseUrl: `http://127.0.0.1:${address.port}`,
      timeoutMs: 10000,
      holdings: [
        { origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company-1' },
      ],
    });
  });

  afterAll(async () => {
    if (previous === undefined) delete process.env.ERPX_NATIVE_FILES_CONFIG;
    else process.env.ERPX_NATIVE_FILES_CONFIG = previous;
    await new Promise<void>((resolve, reject) => server.close(error => (error ? reject(error) : resolve())));
  });

  it('forwards caller user and assignment headers on the command-plan guard path', async () => {
    planBody = { data: { statements: [{ sql: 'SELECT 1', values: [] }] } };
    captured.length = 0;
    await nativeFilesGuard('files_guard_social_no_pending_uploads', 'guard-key-1', 'uploads', ['draft-1', 1700000000000])
      .withContext({
        companyId: 'company-1',
        userId: 'user-1',
        assignmentId: 'assignment-1',
        db: fakeDb(),
        key: 'guard-key-1',
        now: 1700000000000,
      })
      .run();
    expect(captured).toHaveLength(1);
    expect(captured[0]!.url).toContain('/files/command-plan');
    expect(captured[0]!.headers['x-erpx-context-company']).toBe('company-1');
    expect(captured[0]!.headers['x-erpx-context-user']).toBe('user-1');
    expect(captured[0]!.headers['x-erpx-context-assignment']).toBe('assignment-1');
    expect(JSON.parse(captured[0]!.body)).toMatchObject({
      kind: 'files_guard_social_no_pending_uploads',
      companyId: 'company-1',
    });
  });

  it('forwards caller user and assignment headers on the direct command path', async () => {
    captured.length = 0;
    await nativeWrite('SF_REVOKE_DRAFT', [1700000000000, 'record-1', '[]'])
      .withContext({
        companyId: 'company-1',
        userId: 'user-1',
        assignmentId: 'assignment-1',
        key: 'write-key-1',
        now: 1700000000000,
      })
      .run();
    expect(captured).toHaveLength(1);
    expect(captured[0]!.url).toContain('/files/commands');
    expect(captured[0]!.headers['x-erpx-context-user']).toBe('user-1');
    expect(captured[0]!.headers['x-erpx-context-assignment']).toBe('assignment-1');
  });

  it('returns server rows for an executable read without executing on the caller unit', async () => {
    planBody = { data: { rows: [{ id: 'row-1' }, { id: 'row-2' }] } };
    captured.length = 0;
    batchCalls = 0;
    const outcome = await nativeFilesReadAll<{ id: string }>('RD_FILES_SOCIAL_IMAGES', ['["post-1"]', '["post-1"]'], fakeDb(), 'company-1', { userId: 'user-1', assignmentId: 'assignment-1' });
    expect(outcome.results).toEqual([{ id: 'row-1' }, { id: 'row-2' }]);
    expect(batchCalls).toBe(0);
    expect(captured).toHaveLength(1);
    expect(captured[0]!.url).toContain('/files/command-plan');
    expect(captured[0]!.headers['x-erpx-context-user']).toBe('user-1');
    expect(captured[0]!.headers['x-erpx-context-assignment']).toBe('assignment-1');
  });

  it('returns the first server row for a single executable read', async () => {
    planBody = { data: { rows: [{ id: 'row-1' }] } };
    captured.length = 0;
    batchCalls = 0;
    const row = await nativeFilesRead<{ id: string }>('RD_FILES_SET_BY_ID', ['set-1', 'company-1'], fakeDb(), 'company-1', { userId: 'user-1', assignmentId: 'assignment-1' });
    expect(row).toEqual({ id: 'row-1' });
    expect(batchCalls).toBe(0);
    expect(captured[0]!.headers['x-erpx-context-user']).toBe('user-1');
    expect(captured[0]!.headers['x-erpx-context-assignment']).toBe('assignment-1');
  });

  it('executes returned statements on the caller unit for a planned read', async () => {
    planBody = { data: { statements: [{ sql: 'SELECT id FROM attachment_sets', values: [] }] } };
    captured.length = 0;
    batchCalls = 0;
    const outcome = await nativeFilesReadAll<{ id: string }>('RD_FILES_SET_BY_ID', ['set-1', 'company-1'], fakeDb(), 'company-1', { userId: 'user-1', assignmentId: 'assignment-1' });
    expect(outcome.results).toEqual([{ id: 'db-row' }]);
    expect(batchCalls).toBe(1);
  });

  it('requests caller-unit statements for a read on an already-open unit', async () => {
    planBody = { data: { statements: [{ sql: 'SELECT id FROM attachment_sets', values: ['set-1', 'company-1'] }] } };
    captured.length = 0;
    batchCalls = 0;
    const row = await nativeFilesRead<{ id: string }>('RD_FILES_SET_BY_ID', ['set-1', 'company-1'], fakeDb(), 'company-1', { userId: 'user-1', assignmentId: 'assignment-1' });
    expect(row).toEqual({ id: 'db-row' });
    expect(batchCalls).toBe(1);
    expect(captured).toHaveLength(1);
    expect(captured[0]!.headers['x-erpx-files-plan-mode']).toBe('statements');
  });

  it('keeps rows mode for a read on a pool database that can open its own unit', async () => {
    planBody = { data: { rows: [{ id: 'row-1' }] } };
    captured.length = 0;
    batchCalls = 0;
    const poolDb = { ...fakeDb(), transaction: async () => null } as never;
    const row = await nativeFilesRead<{ id: string }>('RD_FILES_SET_BY_ID', ['set-1', 'company-1'], poolDb, 'company-1', { userId: 'user-1', assignmentId: 'assignment-1' });
    expect(row).toEqual({ id: 'row-1' });
    expect(batchCalls).toBe(0);
    expect(captured).toHaveLength(1);
    expect(captured[0]!.headers['x-erpx-files-plan-mode']).toBeUndefined();
  });

  it('requests caller-unit statements for a write descriptor on an already-open unit', async () => {
    planBody = { data: { statements: [{ sql: 'SELECT erpx_files_assert_legacy_writer(?,?)', values: ['set', 'set-1'] }] } };
    captured.length = 0;
    batchCalls = 0;
    await nativeWrite('RD_FILES_ASSERT_LEGACY_WRITER', ['set', 'set-1'])
      .withContext({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', db: fakeDb(), key: 'guard-effect-key-1', now: 1700000000000 })
      .run();
    expect(batchCalls).toBe(1);
    expect(captured[0]!.headers['x-erpx-files-plan-mode']).toBe('statements');
  });

  it('derives a distinct idempotency key per statement kind under one shared batch key', async () => {
    planBody = { data: { statements: [{ sql: 'SELECT 1', values: [] }] } };
    captured.length = 0;
    const context = {
      companyId: 'company-1',
      userId: 'user-1',
      assignmentId: 'assignment-1',
      db: fakeDb(),
      key: '0db20a8f-3a5e-4eb8-85cf-b39ccfb33e7a',
      now: 1700000000000,
    };
    await nativeWrite('SR_002', ['set-1', 'company-1']).withContext(context).run();
    await nativeWrite('SR_003', ['event-1', 'company-1']).withContext(context).run();
    await nativeWrite('SR_002', ['set-1', 'company-1']).withContext(context).run();
    const keys = captured.map(request => request.headers['idempotency-key']);
    expect(keys).toHaveLength(3);
    expect(keys[0]).toMatch(/^0db20a8f-3a5e-4eb8-85cf-b39ccfb33e7a-[0-9a-f]{32}$/);
    expect(keys[1]).toMatch(/^0db20a8f-3a5e-4eb8-85cf-b39ccfb33e7a-[0-9a-f]{32}$/);
    expect(keys[1]).not.toBe(keys[0]);
    expect(keys[2]).toBe(keys[0]);
  });

  it('omits actor headers when the caller context carries no actor', async () => {
    planBody = { data: { statements: [{ sql: 'SELECT 1', values: [] }] } };
    captured.length = 0;
    await nativeFilesGuard('files_guard_social_no_pending_uploads', 'guard-key-2', 'uploads', ['draft-1', 1700000000000])
      .withContext({
        companyId: 'company-1',
        db: fakeDb(),
        key: 'guard-key-2',
        now: 1700000000000,
      })
      .run();
    expect(captured).toHaveLength(1);
    expect(captured[0]!.headers['x-erpx-context-user']).toBeUndefined();
    expect(captured[0]!.headers['x-erpx-context-assignment']).toBeUndefined();
  });
});
