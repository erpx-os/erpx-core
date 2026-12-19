import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, test, vi } from 'vitest';
import { currentAssignmentReadScope, currentAssignmentReadScopeArgs } from '../../../modules/identity-access/server/src/adapters/record-source-authority';
import {
  planIdentityControlRead,
  setIdentityControlReadForTest,
} from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';
import { currentAssignmentReadScopeArgs as publicScopeArgs, identityAccessWorkforceActorScope } from '../../../modules/identity-access/server/src/public/record-source-authority';
import {
  privateFileDenialAuthoritySourceLocks,
  privateFileDenialAuthorityWitness,
} from '../../../modules/identity-access/server/src/adapters/native-private-file-denial-authority';
import type { WorkContext } from '../../../modules/identity-access/server/src/public/authorization';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;

// Pre-dedupe literals captured from HEAD. Rendered helper output must match exactly.
const O_HEAD = `SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE `;
const O_ADMIN_TAIL = ` AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND version=?)`;
const O_REVOKED = `SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id='platform' AND user_id=?`;
const ORACLE_WHERE = `EXISTS(SELECT 1 FROM assignments g WHERE g.id=?)`;
// Lane 142 parity rewrite: the TS head helper is retired; this local oracle
// rebuilds the historical rendered head for byte comparison against the
// native registry statements (SQL_WORKFORCE_ACTOR_SCOPE_*,
// SQL_ADMIN_WORKSPACE_ACTOR_SCOPE*) in control_read_plan.rs.
const renderedHead = (where: string) => `${O_HEAD}${where}`;
const port = readAbsent('adapters/control_read_plan.rs');
const guardOracle: Record<string, string> = {};
for (const m of port.matchAll(/pub const SQL_(GUARD|TAIL)_([A-Z0-9_]+): &str =\s*"((?:[^"\\]|\\.)*)";/g))
  guardOracle[`pc_${m[1]!.toLowerCase()}_${m[2]!.toLowerCase()}`] = m[3]!.replace(/\\"/g, '"');

describe('Identity access read-tail r31 byte oracles', () => {
  test('workforce actor-scope head oracle matches the native registry head byte-identically', () => {
    expect(renderedHead(ORACLE_WHERE)).toBe(`${O_HEAD}${ORACLE_WHERE}`);
    expect(`${renderedHead(ORACLE_WHERE)}${O_ADMIN_TAIL}`).toBe(
      `${O_HEAD}${ORACLE_WHERE} AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND version=?)`);
    expect(renderedHead('')).toBe(O_HEAD);
    // The Rust registry carries this exact head in every workforce scope kind.
    expect(port).toContain(O_HEAD);
    expect(port).toContain('SQL_WORKFORCE_ACTOR_SCOPE_BASE');
    expect(port).toContain('SQL_ADMIN_WORKSPACE_ACTOR_SCOPE');
    expect(port).toContain('pub const IA_WORKFORCE_ACTOR_SCOPE_BASE: &str');
  });

  test('quoted-literal company argument renders the original revoked-session probe', async () => {
    const platformSql = port.match(/pub const SQL_PLATFORM_REVOKED_SESSION: &str =\s*"((?:[^"\\]|\\.)*)";/)?.[1]?.replace(/\\"/g, '"') ?? '';
    expect(platformSql).toBe(O_REVOKED);
    expect(port).toContain('pub const PC_PLATFORM_REVOKED_SESSION: &str = "pc_platform_revoked_session";');
    expect(port).toContain('bdc7017f774b8e9825460a254dfa6127a335cfef97046cf9325419573df4d83d');
    setIdentityControlReadForTest(async (_kind, values) => ({ sql: platformSql, values: [...values] }));
    expect((await planIdentityControlRead('pc_platform_revoked_session', ['session-1', 'user-1'])).sql).toBe(O_REVOKED);
    expect(platformSql).not.toBe(guardOracle['pc_guard_revoked_session_probe']);
    setIdentityControlReadForTest(undefined);
  });
});

describe('Identity access read-tail r31 wiring', () => {
  test('the TS head helper is retired; both call sites plan native kinds and keep binds', () => {
    const helper = readAbsent('adapters/read-tail-family-r31.ts');
    expect((helper.match(/export const workforceActorScopeSql =/g) ?? []).length).toBe(0);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(calls('adapters/admin-workspace.ts', 'workforceActorScopeSql')).toBe(0);
    expect(calls('adapters/attachment-read.ts', 'workforceActorScopeSql')).toBe(0);
    const admin = readAbsent('adapters/admin-workspace.ts');
    const attachment = readAbsent('adapters/attachment-read.ts');
    expect(admin).toContain('pc_admin_workspace_actor_scope');
    expect(admin).toContain('pc_admin_workspace_actor_scope_hr');
    expect(admin).toContain('...args,assignment.id,actor.companyId,assignment.version!');
    expect(attachment).toContain('identityAccessWorkforceActorScope(database,actor)');
    expect(attachment).not.toContain('currentAssignmentReadScope(');
    expect(admin).not.toContain('SELECT 1 FROM(SELECT ?::text company_id');
    expect(attachment).not.toContain('SELECT 1 FROM(SELECT ?::text company_id');
  });

  test('revoked probe stays live in record-source-authority; authorization plans its native kind', () => {
    const recordSrc = readAbsent('adapters/record-source-authority.ts');
    expect(recordSrc).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect(recordSrc).not.toContain('revokedSessionProbeSql');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(port).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe";');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(readAbsent('adapters/native-control-read-plan.ts')).toContain("['pc_guard_revoked_session_probe']: 'e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13'");
    const src = readAbsent('adapters/authorization.ts');
    expect(calls('adapters/authorization.ts', 'revokedSessionProbeSql')).toBe(0);
    expect(src).toContain('pc_platform_revoked_session');
    expect(src).not.toContain(`prepare("SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id='platform'`);
  });

  test('locks, session authority, native kinds and r1-r30 helpers stay untouched', () => {
    const helper = readAbsent('adapters/read-tail-family-r31.ts');
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    const recordSrc = readAbsent('adapters/record-source-authority.ts');
    expect(recordSrc).toContain("identitySourceSql('pc_guard_revoked_session_probe')");
    for (const gone of ['activeRecipientsSql', 'roleAllowsSql', 'samePersonSql', 'grantProbeSql', 'publishedRoleSql', 'sessionExistsSql'])
      expect((recordSrc.match(new RegExp(`export const ${gone} =`, 'g')) ?? []).length, gone).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-family-r30.ts'))).toBe(false);
    expect((readAbsent('adapters/read-tail-family-r29.ts').match(/export const assignmentUserScopeProbeSql =/g) ?? []).length).toBe(0);
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('SELECT * FROM sso_browser_transactions WHERE id=? FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('SELECT * FROM sso_browser_transactions WHERE id=$1 FOR UPDATE');
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });
});

describe('Identity access workforce actor-scope native kinds', () => {
  const baseActor = (): Record<string, unknown> => ({
    assignmentId: 'assignment-1',
    userId: 'user-1',
    role: 'staff',
    companyId: 'company-1',
    branchId: 'branch-1',
    departmentId: 'department-1',
    iam: { identityVersion: 9, roleRevision: 13, queuedAssignmentVersion: 7, emergencyUntil: null },
  });
  const authority = { sessionId: 'session-1', revision: 3, assignmentVersion: 7 };
  const shapes = [
    { kind: 'identity_access_workforce_actor_scope_base', actor: baseActor(), sha: 'c04f56d9ccdfd65708f99f1e1de246208c7972b691e9767e956442b560c525d6' },
    { kind: 'identity_access_workforce_actor_scope_authority', actor: { ...baseActor(), authority }, sha: '9cb46f1888330452c5faf4f3a33f423c172c84658ac40f67ac3e900294fa9c25' },
    { kind: 'identity_access_workforce_actor_scope_hr', actor: { ...baseActor(), iam: { identityVersion: 9, roleRevision: 13, queuedAssignmentVersion: 7, emergencyUntil: null, hrAppointmentVersion: 17 } }, sha: '9154112477ccadd77d8b7fd5931258f810f36ebbcefdceef849a2c8c3ad2bc7b' },
    { kind: 'identity_access_workforce_actor_scope_authority_hr', actor: { ...baseActor(), authority, iam: { identityVersion: 9, roleRevision: 13, queuedAssignmentVersion: 7, emergencyUntil: null, hrAppointmentVersion: 17 } }, sha: 'e9a17b05d89153f6b6b76b0bd27e0cc27467cb56e04681d572a2e6ab877a5147' },
  ] as const;

  afterEach(() => setIdentityControlReadForTest(undefined));

  test('each closed kind resolves from the scope bind count and remains byte-identical to the retired TS builder oracle', async () => {
    for (const shape of shapes) {
      setIdentityControlReadForTest(async kind => ({ sql: guardOracle[kind] ?? '', values: [] }));
      const scope = await currentAssignmentReadScope(shape.actor as never, 'workforce_actor_scope');
      const sql = renderedHead(scope.where);
      expect(port, shape.kind).toContain(shape.sha);
      setIdentityControlReadForTest(async (kind, values) => kind.startsWith('pc_guard_') ? { sql: guardOracle[kind] ?? '', values: [] } : { sql, values: [...values] });
      let captured: { sql: string; values: readonly unknown[] } | undefined;
      const database = {
        prepare: (planned: string) => ({
          bind: (...values: unknown[]) => {
            captured = { sql: planned, values };
            return { first: async () => null };
          },
        }),
      };
      const actor = shape.actor as { companyId: string; branchId: string; departmentId: string };
      const statement = await identityAccessWorkforceActorScope(database as never, actor as never);
      await statement.first();
      expect(captured).toEqual({
        sql,
        values: [actor.companyId, actor.branchId, actor.departmentId, ...scope.args],
      });
      expect(createHash('sha256').update(sql).digest('hex')).toBe(shape.sha);
    }
  });

  test('the public entry publishes the helper and attachment reads plan it', () => {
    expect(readAbsent('public/record-source-authority.ts')).toContain("[16, 'identity_access_workforce_actor_scope_base']");
    expect(readAbsent('public/record-source-authority.ts')).toContain("[26, 'identity_access_workforce_actor_scope_authority_hr']");
    expect(readAbsent('adapters/attachment-read.ts')).toContain('identityAccessWorkforceActorScope');
    expect(readAbsent('adapters/attachment-read.ts')).not.toContain('workforceActorScopeSql');
  });
});

describe('Identity access workforce actor-scope args twin', () => {
  const baseActor = (): Record<string, unknown> => ({
    assignmentId: 'assignment-1',
    userId: 'user-1',
    role: 'staff',
    companyId: 'company-1',
    branchId: 'branch-1',
    departmentId: 'department-1',
    iam: { identityVersion: 9, roleRevision: 13, queuedAssignmentVersion: 7, emergencyUntil: null },
  });
  const authority = { sessionId: 'session-1', revision: 3, assignmentVersion: 7 };
  const shapes = [
    { kind: 'base', binds: 16, actor: baseActor() },
    { kind: 'authority', binds: 22, actor: { ...baseActor(), authority } },
    { kind: 'hr', binds: 20, actor: { ...baseActor(), iam: { identityVersion: 9, roleRevision: 13, queuedAssignmentVersion: 7, emergencyUntil: null, hrAppointmentVersion: 17 } } },
    { kind: 'authority_hr', binds: 26, actor: { ...baseActor(), authority, iam: { identityVersion: 9, roleRevision: 13, queuedAssignmentVersion: 7, emergencyUntil: null, hrAppointmentVersion: 17 } } },
  ];

  afterEach(() => setIdentityControlReadForTest(undefined));

  test('args twin matches the scope helper binds for every shape', async () => {
    setIdentityControlReadForTest(async kind => ({ sql: guardOracle[kind] ?? '', values: [] }));
    for (const shape of shapes) {
      const expected = (await currentAssignmentReadScope(shape.actor as never, 'workforce_actor_scope')).args;
      expect(expected.length, shape.kind).toBe(shape.binds);
      expect(currentAssignmentReadScopeArgs(shape.actor as never), shape.kind).toEqual(expected);
      expect(publicScopeArgs(shape.actor as never), shape.kind).toEqual(expected);
    }
  });

  test('permission denied yields no binds; allowed keeps the base binds', async () => {
    setIdentityControlReadForTest(async kind => ({ sql: guardOracle[kind] ?? '', values: [] }));
    expect(currentAssignmentReadScopeArgs(baseActor() as never, 'roster.read')).toEqual([]);
    expect(await currentAssignmentReadScope(baseActor() as never, 'workforce_actor_scope', 'roster.read')).toEqual({ where: 'FALSE', args: [] });
    const allowed = { ...baseActor(), iam: { identityVersion: 9, roleRevision: 13, queuedAssignmentVersion: 7, emergencyUntil: null, permissions: ['roster.read'] } };
    const scope = await currentAssignmentReadScope(allowed as never, 'workforce_actor_scope', 'roster.read');
    expect(scope.where).toContain(`iam_role_allows(g.role,g.company_id,'roster.read')`);
    expect(scope.args.length).toBe(16);
    expect(currentAssignmentReadScopeArgs(allowed as never, 'roster.read')).toEqual(scope.args);
  });

  test('in-owner residual reads use the args twin; public entry re-exports it', () => {
    expect(readAbsent('adapters/admin-workspace.ts')).toContain('currentAssignmentReadScopeArgs(actor)');
    expect(readAbsent('adapters/admin-workspace.ts')).not.toContain('currentAssignmentReadScope(');
    expect(readAbsent('adapters/queued-command-authority.ts')).toContain('currentAssignmentReadScopeArgs(actor)');
    expect(readAbsent('adapters/queued-command-authority.ts')).not.toContain('currentAssignmentReadScope(');
    expect(readAbsent('adapters/queued-command-authority.ts')).not.toContain('assignmentReadSql');
    const pub = readAbsent('public/record-source-authority.ts');
    expect(pub).toContain('currentAssignmentReadScopeArgs');
    expect(pub).not.toContain('await currentAssignmentReadScope');
  });
});

describe('Identity access private-file denial native witness', () => {
  const ENV = 'ERPX_NATIVE_PRIVATE_FILE_DENIAL_CONFIG';
  const actor = (overrides: Record<string, unknown> = {}) =>
    ({
      companyId: 'company-1',
      userId: 'user-1',
      assignmentId: 'assignment-1',
      role: 'it_admin',
      holdingId: 'holding-1',
      holdingSlug: 'acme',
      authority: { sessionId: 'session-1' },
      ...overrides,
    }) as unknown as WorkContext;
  const database = { prepare: (sql: string) => ({ sql }) } as unknown as SqlDatabase;
  const config = (holdings: unknown[] = [{
    origin: 'https://acme.example.test', host: 'acme.example.test',
    holdingId: 'holding-1', holdingSlug: 'acme',
  }]) => JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:44991', timeoutMs: 1000, holdings });

  afterEach(() => {
    vi.unstubAllEnvs();
  });

  test('the replaced TS image query is gone and the native bridge carries no SQL', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/private-file-denial-authority.ts'))).toBe(false);
    const client = readAbsent('adapters/native-private-file-denial-authority.ts');
    expect(client).not.toMatch(/SELECT |WITH RECURSIVE|jsonb_build_object/i);
    const entry = readAbsent('public/private-file-denial-authority.ts');
    expect(entry).toContain('native-private-file-denial-authority');
    expect(entry).not.toContain('adapters/private-file-denial-authority');
  });

  test('fails closed when the native owner is missing or misconfigured', async () => {
    vi.stubEnv(ENV, undefined);
    await expect(privateFileDenialAuthorityWitness(database, actor())).rejects.toMatchObject({
      code: 'PRIVATE_FILE_DENIAL_AUTHORITY_CONFIGURATION_REQUIRED',
    });
    vi.stubEnv(ENV, 'not-json');
    await expect(privateFileDenialAuthorityWitness(database, actor())).rejects.toMatchObject({
      code: 'PRIVATE_FILE_DENIAL_AUTHORITY_CONFIGURATION_INVALID',
    });
    vi.stubEnv(ENV, config([{ origin: 'http://acme.example.test', host: 'acme.example.test', holdingId: 'holding-1', holdingSlug: 'acme' }]));
    await expect(privateFileDenialAuthorityWitness(database, actor())).rejects.toMatchObject({
      code: 'PRIVATE_FILE_DENIAL_AUTHORITY_CONFIGURATION_INVALID',
    });
  });

  test('routes by exact holding; lane697 witness test-seam setter is absent', async () => {
    const client = readAbsent('adapters/native-private-file-denial-authority.ts');
    expect(client).not.toContain('setPrivateFileDenialWitnessForTest');
    expect(client).not.toContain('testReader');
    expect(client).not.toContain('WitnessReader');
    vi.stubEnv(ENV, config());
    await expect(privateFileDenialAuthorityWitness(database, actor({ holdingSlug: 'other' }))).rejects.toMatchObject({
      code: 'PRIVATE_FILE_DENIAL_AUTHORITY_TARGET_UNAVAILABLE',
    });
  });

  test('preserves the owner source lease without issuing a native read in TypeScript', () => {
    const locks = privateFileDenialAuthoritySourceLocks(database);
    expect(locks).toHaveLength(1);
    // The lease is a planned native statement (no raw `.sql` in TS); pin the
    // kind here and the exact LOCK text in the Rust registry.
    expect(readAbsent('adapters/native-private-file-denial-authority.ts')).toContain(`'pc_lock_iam_permissions_share'`);
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const SQL_LOCK_IAM_PERMISSIONS_SHARE: &str = "LOCK TABLE iam_permissions IN SHARE MODE"');
  });
});

describe('Identity access read-tail r31 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 0', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(372);
    expect(total).toBe(0);
  });
});

describe('native-control-read-plan verified() transaction-control shapes', () => {
  afterEach(() => setIdentityControlReadForTest(undefined));

  test('accepts the pinned savepoint and transaction-control statements', async () => {
    const accepted: Array<[string, string]> = [
      ['pc_savepoint_provider_context', 'SAVEPOINT provider_context_schema'],
      ['pc_release_savepoint_provider_context', 'RELEASE SAVEPOINT provider_context_schema'],
      ['pc_rollback_to_savepoint_provider_context', 'ROLLBACK TO SAVEPOINT provider_context_schema'],
      ['pc_commit', 'COMMIT'],
      ['pc_rollback', 'ROLLBACK'],
    ];
    for (const [kind, sql] of accepted) {
      setIdentityControlReadForTest(async (_kind, values) => ({ sql, values: [...values] }));
      await expect(planIdentityControlRead(kind, [])).resolves.toEqual({ sql, values: [] });
    }
  });

  test('rejects unpinned replies on the sha256 pin with the response-invalid code', async () => {
    for (const sql of ['DROP TABLE t', '/*c*/ SELECT 1', 'ROLLBACKX', 'RELEASE SAVEPOINT', 'SAVEPOINTS x', 'evil_function(?,?)']) {
      setIdentityControlReadForTest(async (_kind, values) => ({ sql, values: [...values] }));
      await expect(planIdentityControlRead('pc_savepoint_provider_context', [])).rejects.toMatchObject({ code: 'IDENTITY_CONTROL_READ_RESPONSE_INVALID' });
    }
  });

  test('accepts the sha256-pinned beta guard fragment', async () => {
    // pc_beta_reviewed_parent_guard is the single PLAN_SHAS-pinned kind whose
    // legitimate shape is a bare guard fragment; the sha256 pin is the
    // integrity boundary, so only the exact pinned bytes are admitted and
    // any other reply for this kind (above) is rejected. Live route:
    // beta-invitation-sources -> planIdentityGuard -> planIdentityControlRead.
    const sql = 'iam_assignment_active(?,?) AND iam_principal_active(?,?,?)';
    setIdentityControlReadForTest(async (_kind, values) => ({ sql, values: [...values] }));
    await expect(planIdentityControlRead('pc_beta_reviewed_parent_guard', ['p', 1, 'i', 'c', 1])).resolves.toEqual({ sql, values: ['p', 1, 'i', 'c', 1] });
  });
});

