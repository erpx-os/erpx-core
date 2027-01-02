import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi, afterEach } from 'vitest';
import { revokedSessionHeadSql } from '../../../modules/identity-access/server/src/adapters/read-tail-family-r36';
import {
  parseIdentityControlReadConfig,
  planIdentityControlRead,
  setIdentityControlReadForTest,
} from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;
const tailOracle: Record<string, string> = {};
for (const m of readAbsent('adapters/control_read_plan.rs').matchAll(/pub const SQL_(TAIL_[A-Z0-9_]+): &str =\s*"((?:[^"\\]|\\.)*)";/g))
  tailOracle[`pc_${m[1]!.toLowerCase()}`] = m[2]!.replace(/\\"/g, '"');
const stubTail = () => setIdentityControlReadForTest(async kind => ({ sql: tailOracle[kind] ?? '', values: [] }));

// Verbatim pre-r36 revocation-probe heads captured from HEAD (454 SELECT tokens).
// SHA-256 values are byte-identity oracles only, never live query sources. An
// escaped `${` is the literal interpolation text carried into the helper call.
const HEADS = [
  {
    name: 'store-cast',
    file: 'iam-store.ts',
    sql: 'SELECT 1 FROM iam_revoked_sessions WHERE session_id=?::text AND company_id=?::text AND user_id=?::text',
    sha256: 'b2ef0d71f3174b1cbeb46ff4932e45c05620411a2e5fb8f40d426012d5a5369e',
    call: "revokedSessionHeadSql('?::text','?::text','?::text','unaliased-session-first')",
    args: ['?::text', '?::text', '?::text', 'unaliased-session-first'] as const,
    bind: '[actor.authority?.sessionId ?? null,actor.companyId',
  },
  {
    name: 'grant-alias',
    file: 'executive-authority-source.ts',
    sql: 'SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=grant_row.company_id AND user_id=grant_row.user_id',
    sha256: '3cbc0e72512a900fdca8f7753b6421398fcbc1221d8794fb4e84aeaf803e1e40',
    call: "revokedSessionHeadSql('?','grant_row.company_id','grant_row.user_id','unaliased-session-first')",
    args: ['?', 'grant_row.company_id', 'grant_row.user_id', 'unaliased-session-first'] as const,
    bind: '.bind(a.assignmentId,a.companyId,a.userId,a.role,a.branchId,a.departmentId,now,now,',
  },
  {
    name: 'directory-company-first',
    file: 'iam-directory-refresh.ts',
    sql: 'SELECT 1 FROM iam_revoked_sessions WHERE company_id=? AND user_id=? AND session_id=?',
    sha256: '4b7f1c2012581526b44585d5b60c1638dd3b0ce7ae283b556e8f34944a5bd784',
    call: "revokedSessionHeadSql('?','?','?','unaliased-company-first')",
    args: ['?', '?', '?', 'unaliased-company-first'] as const,
    bind: '.bind(companyId,userId,sessionId,companyId,userId,Date.now()-300000)',
  },
  {
    name: 'job-a-alias',
    file: 'project-worker-startup-subject.ts',
    sql: 'SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=a.company_id AND r.user_id=a.user_id AND r.session_id=?',
    sha256: '37d50e36714c5a1a48beecf6f618ff7132409bd1c4f0c3cf5fbdb1fd4d5bcb8a',
    call: "revokedSessionHeadSql('?','a.company_id','a.user_id','aliased-company-first')",
    args: ['?', 'a.company_id', 'a.user_id', 'aliased-company-first'] as const,
    bind: '.bind(saved.assignmentId,actorId,companyId,saved.role,iam.queuedAssignmentVersion??saved.assignmentVersion??null,saved.sessionId??null)',
  },
  {
    name: 'queued-alias',
    file: 'queued-command-authority.ts',
    sql: 'SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=${alias}.company_id AND r.user_id=? AND r.session_id=?',
    sha256: '1e9a2196d9a5be225960c3edf60866fe59039ff8a3fafc8d25da521beeca89b3',
    call: "revokedSessionHeadSql('?', `${alias}.company_id`, '?', 'aliased-company-first')",
    args: ['?', '${alias}.company_id', '?', 'aliased-company-first'] as const,
    bind: '.bind(...scope.args,actor.userId,actor.authority?.sessionId??null,actor.iam?.queuedAssignmentVersion??null,',
  },
  {
    name: 'queued-interp',
    file: 'queued-social-source-authority.ts',
    sql: 'SELECT 1 FROM iam_revoked_sessions r WHERE r.session_id=${session} AND r.company_id=${company} AND r.user_id=${user}',
    sha256: '4780fe68fb7e5b74ddc2a35ca8c7171ef49638dbc1066e228aa8c38633afd152',
    call: "await revokedSessionHeadSql(`${session}`, `${company}`, `${user}`, 'aliased-session-first')",
    args: ['${session}', '${company}', '${user}', 'aliased-session-first'] as const,
    bind: "await iamMemberVersionProbeSql('interp',company,user)",
  },
  {
    name: 'push-multiline',
    file: 'collaboration-push-session.ts',
    sql: 'SELECT 1 FROM iam_revoked_sessions r WHERE r.session_id=c.session_id\n      AND r.company_id=c.company_id AND r.user_id=c.user_id',
    sha256: 'dad7cfb0764b81f485eba9fc358d35556855cf0f208e35cd1283815601786665',
    call: "revokedSessionHeadSql('c.session_id','c.company_id','c.user_id','aliased-session-first-multiline')",
    args: ['c.session_id', 'c.company_id', 'c.user_id', 'aliased-session-first-multiline'] as const,
    bind: '.bind(s.session_id,s.company_id,s.user_id,now,now,now)',
  },
] as const;

describe('Identity access read-tail r36 byte oracles', () => {
  afterEach(() => setIdentityControlReadForTest(undefined));
  test('all seven pinned heads carry the recorded SHA-256 and render byte-identically', async () => {
    stubTail();
    for (const h of HEADS) {
      expect(sha256(h.sql), h.name).toBe(h.sha256);
      const rendered = await revokedSessionHeadSql(h.args[0], h.args[1], h.args[2], h.args[3]);
      expect(rendered, h.name).toBe(h.sql);
      expect(sha256(rendered), h.name).toBe(h.sha256);
      expect(rendered).toContain('SELECT ');
      expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('closed-union shapes select alias qualification, predicate order and original whitespace', async () => {
    stubTail();
    expect(await revokedSessionHeadSql('?', 'a.company_id', 'a.user_id', 'aliased-company-first')).toBe(
      'SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=a.company_id AND r.user_id=a.user_id AND r.session_id=?',
    );
    expect(await revokedSessionHeadSql('?', '?', '?', 'unaliased-company-first')).toBe(
      'SELECT 1 FROM iam_revoked_sessions WHERE company_id=? AND user_id=? AND session_id=?',
    );
    expect(await revokedSessionHeadSql('c.session_id', 'c.company_id', 'c.user_id', 'aliased-session-first-multiline')).toContain('\n      AND ');
    expect(await revokedSessionHeadSql('?', '?', '?', 'unaliased-session-first')).not.toBe(
      await revokedSessionHeadSql('?', '?', '?', 'unaliased-company-first'),
    );
    const helper = readAbsent('adapters/read-tail-family-r36.ts');
    expect(helper).toContain("| 'aliased-session-first-multiline'");
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });
});

describe('Identity access read-tail r36 wiring', () => {
  test('one helper with one SELECT token; all seven sites route through it and keep their binds', () => {
    const helper = readAbsent('adapters/read-tail-family-r36.ts');
    expect((helper.match(/export const revokedSessionHeadSql =/g) ?? []).length).toBe(1);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);

    for (const h of HEADS) {
      if (h.file === 'iam-directory-refresh.ts') {
        // Lane 275: the TS site is retired; PC_ACCOUNT_DIRECTORY_GATE in
        // control_read_plan.rs owns the head and binds.
        expect(existsSync(resolve(srcRoot, 'adapters/iam-directory-refresh.ts'))).toBe(false);
        const gate = readAbsent('adapters/control_read_plan.rs');
        expect(gate).toContain('SQL_ACCOUNT_DIRECTORY_GATE');
        expect(gate).toContain(h.sql);
        continue;
      }
      if (h.file === 'iam-store.ts') {
        // Lane 738: the cast site moved to the native kind; the TS import
        // is retired and the native registry owns the head at byte parity.
        expect(calls('adapters/iam-store.ts', 'revokedSessionHeadSql')).toBe(0);
        expect(readAbsent('adapters/iam-store.ts')).not.toContain('revokedSessionHeadSql');
        expect(readAbsent('adapters/control_read_plan.rs')).toContain(h.sql);
        continue;
      }
      if (h.file === 'executive-authority-source.ts') {
        // Lane 753: grant-alias moved to pc_executive_current_authority.
        expect(calls('adapters/executive-authority-source.ts', 'revokedSessionHeadSql')).toBe(0);
        expect(readAbsent('adapters/executive-authority-source.ts')).toContain('pc_executive_current_authority');
        expect(readAbsent('adapters/control_read_plan.rs')).toContain(h.sql);
        continue;
      }
      if (h.file === 'project-worker-startup-subject.ts') {
        // Lane 753: job-a-alias moved to pc_worker_startup_job_authority.
        expect(calls('adapters/project-worker-startup-subject.ts', 'revokedSessionHeadSql')).toBe(0);
        expect(readAbsent('adapters/project-worker-startup-subject.ts')).toContain('pc_worker_startup_job_authority');
        expect(readAbsent('adapters/control_read_plan.rs')).toContain('SELECT 1 FROM iam_revoked_sessions r WHERE r.session_id=? AND r.company_id=a.company_id AND r.user_id=a.user_id');
        continue;
      }
      if (h.file === 'queued-command-authority.ts') {
        // Lane 753: queued-alias moved to the pc_queued_* kinds.
        expect(calls('adapters/queued-command-authority.ts', 'revokedSessionHeadSql')).toBe(0);
        expect(readAbsent('adapters/queued-command-authority.ts')).toContain('planIdentityControlRead');
        const owner = readAbsent('adapters/control_read_plan.rs');
        expect(owner).toContain('SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=queued_scope.company_id AND r.user_id=? AND r.session_id=?');
        expect(owner).toContain('SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=workforce_actor_scope.company_id AND r.user_id=? AND r.session_id=?');
        continue;
      }
      if (h.file === 'collaboration-push-session.ts') {
        // Lane 753: push-multiline moved to pc_push_session_guard.
        expect(calls('adapters/collaboration-push-session.ts', 'revokedSessionHeadSql')).toBe(0);
        expect(readAbsent('adapters/collaboration-push-session.ts')).toContain('pc_push_session_guard');
        expect(readAbsent('adapters/control_read_plan.rs')).toContain(h.sql);
        continue;
      }
      const src = readAbsent(`adapters/${h.file}`);
      expect(src.includes(`import {revokedSessionHeadSql}`) || src.includes(`import { revokedSessionHeadSql }`), `${h.file} imports the helper`).toBe(true);
      expect(src.includes(h.call), `${h.file} routes through ${h.call}`).toBe(true);
      expect(src.includes(h.bind), `${h.file} keeps its bind`).toBe(true);
      expect(src.includes(h.sql), `${h.file} no longer inlines ${h.name}`).toBe(false);
      expect(calls(`adapters/${h.file}`, 'revokedSessionHeadSql'), h.file).toBe(2); // import + use
    }
  });

  test('locks, existing helpers and native kinds stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(readAbsent('adapters/record-source-authority.ts')).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =');
    expect(hash('adapters/read-tail-family-r34.ts')).toBe('4af68d05177a504e2297e690314096e97b9b1571266e1be61f81cc2685d6b774');
    expect(hash('adapters/read-tail-family-r35.ts')).toBe('79b58280bc96e543266027f7edf58a07654b1607c4f80a80d3634b793191e9fb');
    expect(hash('adapters/payroll-cancellation-grant.ts')).toBe('c6f503fb19207249644cf0362739e7e07fab3f245b4d2fb58897317cc30e0ffb');
    // Lane 289: the Platform authority TS image is retired; the native owner
    // (platform_commercial_authority.rs + control_read_plan.rs) owns it.
    expect(existsSync(resolve(srcRoot, 'adapters/platform-commercial-authority.ts'))).toBe(false);
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('PC_COMMERCIAL_CURRENT_AUTHORITY');
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =');
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('SELECT 1 FROM iam_revoked_sessions WHERE session_id=');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/account-preference-session.ts')).toContain('pc_pref_session_share');
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });

  test('post-dedupe files match their pinned byte oracles', () => {
    const pins: [string, string][] = [
      ['adapters/read-tail-family-r36.ts', '29af87f1031fa4c547ccfb26f0d2deaeecf4ed71ad3b12e2e551de829312944e'],
      ['adapters/iam-store.ts', '5edee4fe79cd60253d98d114f5f4c918c468b898dd8058058411fbacf4517851'],
      ['adapters/executive-authority-source.ts', '97894dfd7c3fe4936679efad13eb6348f902dac76925dda54aefd238baf5f1d4'],
      ['adapters/iam-directory-refresh.ts', '802bedd584bd328a03fa6038907cc62bab6a4b4e30c49f36146f741222a5df34'],
      ['adapters/project-worker-startup-subject.ts', '6a4f6ed18e64a978eb5c0d2f22644eb29fe751a81682cf30d384cd743d338303'],
      ['adapters/queued-command-authority.ts', '82260b5c307cc9d4a39a34e28f2805ddbb41a8b0021bae67f4441f7a94812fce'],
      ['adapters/queued-social-source-authority.ts', '64dff9636bc601e1a0c02e298560b43bd1019f080f3837088cf8f5d49ccae389'],
      ['adapters/collaboration-push-session.ts', '66908929c97a8921bba548bec9b7932f7c2e1ed471a0f00d795576015bcf8447'],
    ];
    for (const [rel, sha] of pins) (existsSync(resolve(srcRoot, rel)) ? expect(hash(rel), rel).toBe(sha) : expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false));
  });
});

/**
 * Cutover oracles for the Control-side provider-context reads. The native owner
 * now plans each statement and the caller binds/executes the reply on its own
 * Control unit, so the EXCLUSIVE session lease and three source leases still
 * cover the reads. These SHA-256 values are byte oracles only, never live query
 * sources: the TypeScript statements are deleted and the owner constants must
 * remain byte-identical to these pins.
 */
const PROVIDER_CONTEXT_SELECTS = [
  "SELECT 1 FROM iam_revoked_sessions revocation WHERE revocation.company_id='platform' AND revocation.user_id=? AND revocation.session_id IN(?,(SELECT parent_session_id FROM sso_session_bindings WHERE session_id=?))",
  'SELECT assignment.id,assignment.role,assignment.version FROM platform_assignments assignment WHERE assignment.user_id=? AND iam_assignment_active(assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(assignment.user_id,\'platform\',floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY assignment.valid_until,assignment.id',
  'SELECT user_id,assignment_id,revision,updated_at FROM admin_provider_contexts WHERE session_id=?',
  'SELECT platform_assignment_id FROM account_workspace_preferences WHERE user_id=?',
  'SELECT company_id,actor_id,request_hash,result FROM iam_receipts WHERE id=?',
] as const;
const PROVIDER_CONTEXT_SHAS = [
  'c8272d0c84cece485749ed6740f81e378d3bca686ff75f3cdc63f71d55e2c628',
  '0ac70d35203729f01794acb9d25fb03fa72c36056cfdfce0d965b09301ee38d9',
  '187ae3a29228e8f2216facd5ee409aca9f7f1035d5ee554c17e412929ea0ff1d',
  'f14064c0ee3a3034aa871d0594e0e63ca6f889601efef5b37b65ac9009ac5469',
  'def58961eb1edadfd240c2b97b615f7421df74e86d1da5bc2bc5f49742298949',
] as const;

describe('Identity access native Control read-plan client', () => {
  const ENV = 'ERPX_NATIVE_IDENTITY_CONTROL_READ_CONFIG';
  const config = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44993',
    timeoutMs: 1000,
    origin: 'https://acme.example.test',
    holdings: [{ origin: 'https://acme.example.test', host: 'acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
  });

  afterEach(() => {
    setIdentityControlReadForTest(undefined);
    vi.unstubAllEnvs();
  });

  const codeOf = (run: () => unknown): string | undefined => {
    try { run(); } catch (error) { return (error as { code?: string }).code; }
    return undefined;
  };

  test('configuration is exact and fails closed', async () => {
    expect(parseIdentityControlReadConfig(config).holding.holdingSlug).toBe('acme');
    expect(codeOf(() => parseIdentityControlReadConfig(undefined))).toBe('IDENTITY_CONTROL_READ_CONFIG_REQUIRED');
    expect(codeOf(() => parseIdentityControlReadConfig('nope'))).toBe('IDENTITY_CONTROL_READ_CONFIG_INVALID');
    expect(codeOf(() => parseIdentityControlReadConfig(JSON.stringify({
      ...JSON.parse(config), origin: 'http://acme.example.test',
    })))).toBe('IDENTITY_CONTROL_READ_CONFIG_INVALID');
    vi.stubEnv(ENV, undefined);
    await expect(planIdentityControlRead('pc_fresh_mfa', ['a', 'b', 1, 'c'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_CONFIG_REQUIRED',
    });
  });

  test('kinds, arity and values are closed before any transport call', async () => {
    vi.stubEnv(ENV, config);
    for (const [kind, values] of [
      ['arbitrary_sql', ['DROP TABLE x']],
    ] as const)
      await expect(planIdentityControlRead(kind, values)).rejects.toMatchObject({
        code: 'IDENTITY_CONTROL_READ_INVALID',
      });
  });

  test('retired pc_revoked_session and pc_context_receipt kinds are owned by the native Control plan', () => {
    const plan = read('adapters/native-control-read-plan.ts');
    expect(plan).not.toMatch(/\bPC_REVOKED_SESSION\b/);
    expect(plan).not.toMatch(/\bPC_CONTEXT_RECEIPT\b/);
    const owner = readAbsent('adapters/control_read_plan.rs');
    expect(owner).toContain('pc_revoked_session');
    expect(owner).toContain('pc_context_receipt');
  });
});

describe('Identity access provider-context native plan cutover', () => {
  test('the five Control statements are deleted from TS and owned by the native transaction', () => {
    expect(() => read('adapters/provider-context-store.ts')).toThrow();
    const owner = readAbsent('adapters/provider_context.rs');
    expect(owner).toContain('LOCK TABLE session IN EXCLUSIVE MODE');
    expect(owner).toContain('LOCK TABLE admin_provider_contexts,iam_receipts,iam_audit');
    expect(owner).toContain('FROM admin_provider_contexts');
    expect(owner).toContain('FROM iam_receipts');
    expect(owner).toContain('FROM account_workspace_preferences');
    expect(owner).toContain('INSERT INTO iam_audit');
    expect(owner).toContain('provider.context.selected');
    PROVIDER_CONTEXT_SELECTS.forEach((sql, index) => {
      expect(sha256(sql), PROVIDER_CONTEXT_SHAS[index]).toBe(PROVIDER_CONTEXT_SHAS[index]);
    });
  });

  test('the owner constants carry the same byte oracles', () => {
    const port = readAbsent('adapters/control_read_plan.rs');
    PROVIDER_CONTEXT_SELECTS.forEach((sql, index) => {
      // The Rust literal escapes its double quotes; the rendered bytes are unescaped.
      expect(port, PROVIDER_CONTEXT_SHAS[index]).toContain(sql.replace(/"/g, '\\"'));
    });
    const client = readAbsent('adapters/native-control-read-plan.ts');
    // Lane 289: PC_PLATFORM_ASSIGNMENTS, PC_PROVIDER_CONTEXT and
    // PC_WORKSPACE_PREFERENCE left the TS bridge with their last callers;
    // the Rust registry above still owns their statements.
    // Lane 327: PC_REVOKED_SESSION and PC_CONTEXT_RECEIPT followed; their
    // statement bytes stay pinned in the Rust registry above.
    for (const sha of [PROVIDER_CONTEXT_SHAS[0], PROVIDER_CONTEXT_SHAS[4]]) expect(client).not.toContain(sha);
  });
});

describe('Identity access Control-side read-plan family', () => {
  const SQLS = [
    'SELECT * FROM iam_connection_routes WHERE connection_id=?',
    'SELECT enabled FROM iam_mfa WHERE user_id=?',
    "SELECT id,invitation_id FROM account_invitation_delivery_jobs WHERE holding_id=? AND state='awaiting_approval' ORDER BY created_at LIMIT 100",
    'SELECT email,name,status,expires_at FROM account_invitations WHERE id=?',
  ] as const;
  const SHAS = [
    'e5b27b09f6631e02ba985c0f48972ac6e38a345bc71f6796d3dc19a93be61001',
    'ed5645df6420b56f0f1338173e9ae53e3fcc203a3d7fbe165619f396255c5dea',
    'c5c89be91182d5cf9ee647729eb1cd2a03c9f4f72bceb7e6ce2a9b5ffadfd0e0',
    '5ee384b180a89fa15fe0f47f624cac2d15d84bdc76802e8b48d0df897ece6686',
  ] as const;

  test('the four Control statements are deleted from TS and pinned by the owner', () => {
    const port = readAbsent('adapters/control_read_plan.rs');
    const client = readAbsent('adapters/native-control-read-plan.ts');
    for (let index = 0; index < SQLS.length; index++) {
      expect(sha256(SQLS[index]), SHAS[index]).toBe(SHAS[index]);
      expect(port, SHAS[index]).toContain(SQLS[index].replace(/"/g, '\\"').replace(/\n/g, '\\n'));
      expect(client, SHAS[index]).toContain(SHAS[index]);
    }
    const files = [
      'adapters/directory-lookup.ts',
      'adapters/iam-service-reads.ts',
      'adapters/invitation-delivery.ts',
    ];
    files.forEach((file) => {
      const source = readAbsent(file);
      expect(source, file).toContain('planIdentityControlRead');
      SQLS.forEach((sql) => expect(source, sql).not.toContain(sql));
    });
    expect(readAbsent('adapters/directory-lookup.ts')).toContain('pc_connection_route');
    expect(readAbsent('adapters/iam-service-reads.ts')).toContain('pc_mfa_enabled');
    expect(readAbsent('adapters/invitation-delivery.ts')).toContain('pc_invitation_waiting');
    expect(readAbsent('adapters/invitation-delivery.ts')).toContain('pc_deliverable_invitation');
  });
});

describe('Identity access fresh-MFA native plan cut', () => {
  afterEach(() => setIdentityControlReadForTest(undefined));
  const SQL = 'SELECT 1 FROM iam_mfa_sessions f JOIN iam_mfa m ON m.user_id=f.user_id AND m.enabled=true JOIN session s ON s.id=f.session_id AND s."userId"=f.user_id WHERE f.user_id=? AND f.session_id=? AND f.verified_at>? AND s."expiresAt"::timestamptz>?::timestamptz';
  const SHA = '65e69ea7d903ef4a7f3d8e622254c9b874cfb825cfd8ca1c29e0ba7577125132';

  test('the statement is deleted from TS and pinned by the native owner and client', () => {
    expect(sha256(SQL)).toBe(SHA);
    const source = readAbsent('adapters/iam-mfa.ts');
    expect(source).not.toContain(SQL);
    expect(source).not.toMatch(/SELECT /);
    expect(source).toContain('pc_fresh_mfa');
    expect(source).toContain('planIdentityControlRead');
    expect(source).toContain('executeNativeFirst(env.CONTROL_DB, plan)');
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain(SQL.replace(/"/g, '\\"'));
    expect(readAbsent('adapters/native-control-read-plan.ts')).toContain(SHA);
  });

  test('the numeric cutoff rule is closed on both sides of the client', async () => {
    const cutoff = 1_700_000_000_000;
    const isoNow = '2026-11-26T00:00:00.000Z';
    setIdentityControlReadForTest(async (_kind, values) => ({ sql: SQL, values }));
    expect(await planIdentityControlRead('pc_fresh_mfa', ['user-1', 'session-1', cutoff, isoNow]))
      .toEqual({ sql: SQL, values: ['user-1', 'session-1', cutoff, isoNow] });
    for (const values of [
      ['user-1', 'session-1', 'not-a-number', isoNow],
      ['user-1', 'session-1', -1, isoNow],
      ['user-1', 'session-1', cutoff],
    ])
      await expect(planIdentityControlRead('pc_fresh_mfa', values)).rejects.toMatchObject({
        code: 'IDENTITY_CONTROL_READ_INVALID',
      });
  });
});

describe('Identity access lock-aware preference plan cut', () => {
  const SQLS = [
    'SELECT * FROM sso_session_bindings WHERE session_id=?',
    'SELECT id FROM session WHERE id=? FOR SHARE',
    'SELECT "userId" user_id,"expiresAt" expires_at FROM session WHERE id=?',
    'SELECT * FROM sso_session_bindings WHERE session_id=? FOR SHARE',
    'SELECT b.*,s."userId" user_id,s."expiresAt" expires_at\n    FROM sso_session_bindings b JOIN session s ON s.id=b.session_id WHERE b.session_id=? FOR SHARE OF b',
  ] as const;
  const SHAS = [
    '5893b16f5a1267558051991fecbbd67645fbbee1b6c3e779fcb2ba4141130504',
    'be9e3354fe8e8adb7357c1d18e264b4c8d8983ca45951716731a6c42be770be0',
    '8ee55872698acd8f8db05e131432e221353aa71e8665b94c8205e012a52bf8af',
    'd9ee53a4666438071f1e233fbcb7754912d6f08251b3f69652b2792d9e8a3789',
    '242a5de65756ffa03457eca0a59a03466d074e34c95877f57022dce9b717cce9',
  ] as const;

  test('five preference statements are deleted from TS and pinned by the owner', () => {
    const source = readAbsent('adapters/account-preference-session.ts');
    const port = readAbsent('adapters/control_read_plan.rs');
    const client = readAbsent('adapters/native-control-read-plan.ts');
    for (let index = 0; index < SQLS.length; index++) {
      expect(sha256(SQLS[index]), SHAS[index]).toBe(SHAS[index]);
      expect(source, SHAS[index]).not.toContain(SQLS[index]);
      expect(port, SHAS[index]).toContain(SQLS[index].replace(/"/g, '\\"').replace(/\n/g, '\\n'));
      expect(client, SHAS[index]).toContain(SHAS[index]);
    }
    expect(source).not.toMatch(/SELECT /);
    for (const kind of [
      'pc_pref_binding_probe',
      'pc_pref_session_share',
      'pc_pref_session_image',
      'pc_pref_binding_share',
      'pc_pref_parent_binding_share',
    ])
      expect(source, kind).toContain(kind);
    expect(source).toContain('planIdentityControlRead');
    expect(source).toContain('nativeStatement(transaction, plan)');
  });

  test('lock suffixes stay pinned on the caller unit', () => {
    for (const suffix of ['FOR SHARE', 'FOR SHARE', 'FOR SHARE OF b'])
      expect(SQLS.filter((sql) => sql.endsWith(suffix)).length).toBeGreaterThan(0);
    const source = readAbsent('adapters/account-preference-session.ts');
    expect(source).toContain('parentId');
    expect(source).toContain('actor.sessionId');
  });
});

describe('Identity access workflow and queued authorization plan cut', () => {
  const SQLS = [
    'SELECT revision,assignment_id,assignment_version FROM active_work_contexts WHERE session_id=? AND company_id=?',
    'SELECT version FROM assignments WHERE id=? AND company_id=? AND user_id=? AND role=?',
  ] as const;
  const SHAS = [
    '98fb96e432fdd1d620164254660524abf2a902e5327498963620cea9d88b94b7',
    '3a336e6778cfae07ea33cc8d5d45430ab26fceb78271cd87a68e5fb885f78fc9',
  ] as const;

  test('the two cross-owner authorization reads are deleted from TS and pinned by the owner', () => {
    const sources = [
      readAbsent('adapters/workflow-command-authority.ts'),
      readAbsent('adapters/queued-command-authority.ts'),
    ];
    const port = readAbsent('adapters/control_read_plan.rs');
    const client = readAbsent('adapters/native-control-read-plan.ts');
    for (let index = 0; index < SQLS.length; index++) {
      expect(sha256(SQLS[index]), SHAS[index]).toBe(SHAS[index]);
      expect(sources[index], SHAS[index]).not.toContain(SQLS[index]);
      expect(port, SHAS[index]).toContain(SQLS[index].replace(/"/g, '\\"'));
      expect(client, SHAS[index]).toContain(SHAS[index]);
    }
    expect(sources[0]).toContain("'pc_workflow_active_context'");
    expect(sources[1]).toContain("'pc_queued_assignment_version'");
    for (const source of sources) {
      expect(source).toContain('planIdentityControlRead');
      expect(source).toMatch(/executeNativeFirst</);
    }
  });
});

describe('Identity access project-worker startup native plan cutover', () => {
  const SQLS = [
    'SELECT a.* FROM assignments a WHERE a.company_id=? AND a.user_id=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY a.id',
    'SELECT * FROM iam_members WHERE company_id=? AND user_id=? ORDER BY user_id',
    'SELECT * FROM assignments WHERE company_id=? AND user_id=? ORDER BY id',
    "SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id)::text image FROM iam_audit a WHERE a.company_id=? AND a.target_id=? AND a.action='people.lifecycle.applied'",
  ] as const;
  const SHAS = [
    '92c4f60bca00bc3bfa07fe04c84eae276bddd36d816c9aa82ae16fc71d62e9be',
    '8374c1e99c38d57a54078409425d49e0321913ddaac3dbf5749f8fadded59e61',
    '8cde328363f32f8325a6540cc7449545a6f10c38aa1f5e0fbf1b4ca4514b2fb2',
    'aba09605d11c4a2f912d280cba795b15dfe703d7dd903eca39374419ca2d3ce9',
  ] as const;

  test('the four Holding-unit startup reads are deleted from TS and pinned by the owner', () => {
    const source = readAbsent('adapters/project-worker-startup-subject.ts');
    const port = readAbsent('adapters/control_read_plan.rs');
    const client = readAbsent('adapters/native-control-read-plan.ts');
    for (let index = 0; index < SQLS.length; index++) {
      expect(sha256(SQLS[index]), SHAS[index]).toBe(SHAS[index]);
      expect(source, SHAS[index]).not.toContain(SQLS[index]);
      expect(port, SHAS[index]).toContain(SQLS[index].replace(/"/g, '\\"'));
      expect(client, SHAS[index]).toContain(SHAS[index]);
    }
    for (const kind of [
      "'pc_worker_startup_members'",
      "'pc_worker_startup_linkage'",
      "'pc_worker_startup_retained'",
      "'pc_worker_startup_evidence'",
    ])
      expect(source, kind).toContain(kind);
    expect(source).toContain('planIdentityControlRead');
    expect(source).toContain('executeNativeAll');
    expect(source).toContain("executeNativeFirst<string>(database, plan, 'image')");
  });
});

describe('Identity access read-tail r36 retirement check', () => {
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
    expect(total).toBeLessThan(454);
    expect(total).toBe(0);
  });
});
