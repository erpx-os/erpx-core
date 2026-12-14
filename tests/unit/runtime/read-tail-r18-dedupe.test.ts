import { afterAll, beforeAll, beforeEach, describe, expect, test } from 'vitest';
import { createServer } from 'node:http';
import { readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import {
  controlPlaneReadConfigured,
  parseControlPlaneConfig,
  planRuntimeControlPlane,
} from '../../../platform/runtime/server/src/adapters/native-runtime-control-plane';
import {
  executiveConnectionHoldingBindingSql,
  executiveReportRevisionsSql,
  executiveReportSharesSql,
  executiveReportsSql,
  executiveTokenActiveSql,
  executiveTokenByHashSql,
  holdingBindingsSql,
  jobsActiveHoldingBindingsSql,
  jobsHoldingBindingByIdSql,
  jobsUsageHoldingBindingsSql,
  mcpDashboardHead,
  mcpDashboardTail,
  reportByIdCompany,
  reportByIdVersion,
  reportLibraryJoin,
  reportLockSql,
  reportRevisionByVersion,
  reportRevisionsRecent,
  reportShareByIdVersion,
  reportShareByRecipient,
  reportShareForReportAlias,
  reportShareForUser,
  reportSharesById,
  reportSharesByReport,
  reportSharesSet,
  reportVersionGuardSql,
} from '../../../platform/runtime/server/src/adapters/read-tail-sql';
import {
  projectDependencyRowsHead,
  projectOwnerOrMemberColumnSql,
  projectOwnerOrMemberSql,
} from '../../../platform/runtime/server/src/adapters/executive/read-tail-r43';

const srcRoot = resolve(__dirname, '../../../platform/runtime/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const rust = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const tails = () =>
  JSON.parse(readFileSync(resolve(adapterDir, 'read-tail-sources.json'), 'utf8')) as Record<string, string>;
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Byte oracles captured before the r18 fold. The catalog-presence family now
// lives in the native control-plane port; the TypeScript builder is deleted.
const probes = [
  ['receipt table', 'SELECT to_regclass(\'public.erpx_migrations\') IS NOT NULL present',
    '99325b8fb076cf1e15812dd9fb5e59e1a098fc2ea9a535be895340d53627aa6d'],
  ['coverage procedure', 'SELECT to_regprocedure(\'ensure_work_cache_coverage()\') IS NOT NULL present',
    '67f61d9f5431fb9214ad80eaf84c8b21fb1309bc3d87c8f0ce9bedcccaeeb967'],
] as const;

const kpi = () => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
    }
  };
  walk(srcRoot);
  return total;
};

describe('runtime r18 catalog-presence family cut over to the native port', () => {
  test.each(probes)('%s probe is byte-identical in the native Rust port', (_label, before, digest) => {
    const port = rust('adapters/postgres/control_plane.rs');
    expect(port).toContain(before);
    expect(sha(before)).toBe(digest);
    expect(before.match(/\?|\$\d/g)).toBeNull();
    readOnly(before);
  });

  test('migrations.ts plans both probes and inlines neither', () => {
    const migrations = src('runtime/migrations.ts');
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_receipt_table_present')");
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_coverage_procedure_present')");
    for (const probe of probes) expect(migrations, probe[1]).not.toContain(probe[1]);
    expect(migrations).toContain(".first<boolean>('present')");
    expect(migrations).toContain('.rows[0].present');
  });

  test('the TypeScript builder is deleted and no foreign caller remains', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('catalogObjectExistsSql');
    expect(shared).not.toContain('selectHeadSql');
    const foreign: string[] = [];
    const collect = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) collect(path);
        else if (entry.name.endsWith('.ts') && readFileSync(path, 'utf8').includes('catalogObjectExistsSql')) foreign.push(path);
      }
    };
    collect(srcRoot);
    expect(foreign).toEqual([]);
  });

  test('session locks and unrelated read families are untouched', () => {
    const migrations = src('runtime/migrations.ts');
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_migration_lock')");
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_migration_unlock')");
    const postgres = src('runtime/postgres.ts');
    expect(postgres).toContain("planRuntimeControlPlane('runtime_rd_object_lock',[lock])");
    const contract = tails();
    for (const [key, table] of [
      ['holdingBindings', 'holding_bindings'],
      ['executiveGenerationJobs', 'executive_generation_jobs'],
      ['runtimeHealth', 'runtime_health'],
      ['executiveReportShares', 'executive_report_shares'],
      ['executiveReportRevisions', 'executive_report_revisions'],
      ['executiveReports', 'executive_reports'],
    ] as const) {
      expect(contract[key]).toContain('SELECT {columns} FROM ');
      expect(contract[key]).toContain(table);
    }
    expect(src('read-tail-sql.ts')).not.toMatch(/SELECT |INSERT |DELETE |UPDATE /);
  });

  test('retirement:ts-statements records BEFORE=30 strictly lower to 0', () => {
    expect(kpi()).toBe(0);
    expect(kpi()).toBeLessThan(30);
  });
});

const ENV = 'ERPX_NATIVE_RUNTIME_CONTROL_PLANE_CONFIG';
let cfg: string;
let response: { body: unknown; status: number };
let observed: { url: string; host: string | undefined; body: string };
const server = createServer(async (request, result) => {
  const chunks: Buffer[] = [];
  for await (const chunk of request) chunks.push(Buffer.from(chunk));
  observed = {
    url: request.url ?? '',
    host: request.headers.host,
    body: Buffer.concat(chunks).toString('utf8'),
  };
  result.writeHead(response.status, { 'content-type': 'application/json' });
  result.end(JSON.stringify(response.body));
});
beforeAll(async () => {
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('Expected a loopback listener');
  cfg = JSON.stringify({
    privateBaseUrl: `http://127.0.0.1:${address.port}`,
    timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h001' }],
  });
});
beforeEach(() => { response = { body: {}, status: 503 }; });
afterAll(() => new Promise<void>((resolve, reject) => {
  server.close(error => error ? reject(error) : resolve());
}));
const env = (raw: string | undefined = cfg): Record<string, string | undefined> => ({ [ENV]: raw });
const reply = (body: unknown, status = 200) => { response = { body, status }; };

describe('native runtime control-plane read client', () => {
  test('emits no SQL and plans only registered kinds', () => {
    const client = src('native-runtime-control-plane.ts');
    expect(client).not.toMatch(/SELECT\s/i);
    expect(client).not.toContain('export const RD_');
    const ingress = rust('adapters/control_plane_read_port.rs');
    for (const kind of [
      'runtime_rd_migration_receipts',
      'runtime_rd_migration_checksum',
      'runtime_rd_receipt_table_present',
      'runtime_rd_coverage_procedure_present',
      'runtime_rd_coverage_refresh',
      'runtime_rd_runtime_health',
    ]) {
      expect(client).toContain(kind);
      expect(ingress).toContain(kind);
    }
  });

  test('configuration fails closed', () => {
    expect(controlPlaneReadConfigured({ [ENV]: undefined })).toBe(false);
    expect(controlPlaneReadConfigured(env(cfg))).toBe(true);
    for (const raw of [
      undefined,
      '',
      'not-json',
      JSON.stringify({ ...JSON.parse(cfg), privateBaseUrl: 'http://127.0.0.1:3100' }),
      JSON.stringify({ ...JSON.parse(cfg), timeoutMs: 100 }),
      JSON.stringify({ ...JSON.parse(cfg), holdings: [] }),
    ]) expect(() => parseControlPlaneConfig(raw)).toThrow("The native Runtime control-plane service is unavailable.");
  });

  test('plans pass through owner SQL and binds byte-for-byte', async () => {
    const sql = 'SELECT checksum FROM erpx_migrations WHERE name=$1';
    reply({ data: { sql, values: ['a.sql'] } });
    expect(await planRuntimeControlPlane('runtime_rd_migration_checksum', ['a.sql'], env())).toEqual({
      sql,
      values: ['a.sql'],
    });
    expect(observed.url).toBe('/api/v1/holdings/acme/runtime/control-plane-read-port');
    expect(observed.host).toBe('acme.jesadakorn.com');
    expect(observed.body).toBe(JSON.stringify({ kind: 'runtime_rd_migration_checksum', values: ['a.sql'] }));
  });

  test('rejects unknown kinds, arity mismatch and malformed replies', async () => {
    await expect(planRuntimeControlPlane('SELECT 1', [], env())).rejects.toMatchObject({ status: 503, code: "RUNTIME_CONTROL_PLANE_READ_INVALID" });
    reply({ data: { sql: 'SELECT 1', values: [] } });
    await expect(planRuntimeControlPlane('runtime_rd_migration_checksum', ['a.sql'], env())).rejects.toMatchObject({ status: 503, code: "NATIVE_RUNTIME_CONTROL_PLANE_RESPONSE_INVALID" });
    reply({ data: { sql: 'UPDATE x SET y=1', values: [] } });
    await expect(planRuntimeControlPlane('runtime_rd_migration_receipts', [], env())).rejects.toMatchObject({ status: 503, code: "NATIVE_RUNTIME_CONTROL_PLANE_RESPONSE_INVALID" });
    reply({}, 503);
    await expect(planRuntimeControlPlane('runtime_rd_migration_receipts', [], env())).rejects.toMatchObject({ status: 503, code: "RUNTIME_CONTROL_PLANE_READ_FAILED" });
  });
});

describe('runtime UTC-date read family cut over to the native port', () => {
  const utcSql = "SELECT to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') utc_date";

  test('the byte oracle is owned verbatim by the Rust port', () => {
    const ingress = rust('adapters/control_plane_read_port.rs');
    expect(ingress).toContain(utcSql);
    expect(sha(utcSql)).toBe('c1b53ea237f832b5519ec95877078c89286fa698da4e312c06fb59f0522f02de');
    expect(utcSql.length).toBe(74);
    expect(utcSql).not.toMatch(/\$\d|\?/);
    expect(utcSql).toMatch(/^SELECT /);
  });

  test('crm-evidence.ts plans the read and keeps no literal', () => {
    const crm = src('executive/crm-evidence.ts');
    expect(crm).not.toContain(utcSql);
    expect(crm).toContain("planRuntimeControlPlane('runtime_rd_utc_date')");
    expect(crm).toContain('database.prepare(plan.sql).bind(...plan.values).first<{');
    expect(crm).toContain('utc_date: string;');
    const client = src('native-runtime-control-plane.ts');
    const ingress = rust('adapters/control_plane_read_port.rs');
    expect(client).toContain('runtime_rd_utc_date');
    expect(ingress).toContain('runtime_rd_utc_date');
  });

  test('the planned UTC read executes on the caller unit without binds', async () => {
    reply({ data: { sql: utcSql, values: [] } });
    const plan = await planRuntimeControlPlane('runtime_rd_utc_date', [], env());
    expect(plan).toEqual({ sql: utcSql, values: [] });
    expect(observed.body).toBe(JSON.stringify({ kind: 'runtime_rd_utc_date', values: [] }));
  });
});


describe('runtime session-health read family cut over to the native port', () => {
  const healthSql = "SELECT current_setting('lock_timeout') AS value";

  test('the byte oracle is owned verbatim by the Rust control-plane port', () => {
    const port = rust('adapters/postgres/control_plane.rs');
    const ingress = rust('adapters/control_plane_read_port.rs');
    expect(port).toContain(healthSql);
    expect(ingress).toContain('RD_RUNTIME_HEALTH');
    expect(sha(healthSql)).toBe('689f028e520f23f09000751de1b0f09a1ff13e458ae129bfc8c6712d76bea3d2');
    expect(healthSql.length).toBe(47);
    expect(healthSql).not.toMatch(/\$\d|\?/);
  });

  test('postgres.ts plans the read on the caller client and keeps no literal', () => {
    const postgres = src('runtime/postgres.ts');
    expect(postgres).not.toContain(healthSql);
    expect(postgres).toContain("planRuntimeControlPlane('runtime_rd_runtime_health')");
    expect(postgres).toContain('client.query<{value:string}>(healthPlan.sql,[...healthPlan.values])');
    expect(postgres).toContain("if(!priorTimeout)throw new Error('OBJECT_LOCK_TIMEOUT_UNAVAILABLE')");
    expect(src('native-runtime-control-plane.ts')).toContain('runtime_rd_runtime_health');
  });

  test('the planned health read keeps its projection and bind count', async () => {
    reply({ data: { sql: healthSql, values: [] } });
    const plan = await planRuntimeControlPlane('runtime_rd_runtime_health', [], env());
    expect(plan).toEqual({ sql: healthSql, values: [] });
    expect(observed.body).toBe(
      JSON.stringify({ kind: 'runtime_rd_runtime_health', values: [] }),
    );
  });
});

describe('runtime object advisory-lock family cut over to the native planner', () => {
  const lockSql = 'SELECT pg_advisory_lock(hashtextextended($1,0))';
  const unlockSql = 'SELECT pg_advisory_unlock(hashtextextended($1,0)) AS released';
  const xactSql = 'SELECT pg_advisory_xact_lock(hashtextextended($1,0))';
  const oracles = [
    ['runtime_rd_object_lock', lockSql, 47, '2178dcd09cbf4b262537e2a65e44072d2489dc5ad6ab6e0550834573a06f8af2'],
    ['runtime_rd_object_unlock', unlockSql, 61, '0fe1c33ce60de290dafc243a4438bf222c0f00c91c24967112d47cad77157a9b'],
    ['runtime_rd_object_xact_lock', xactSql, 52, '1a6751ba70ff65d15e989d0a11b3d8d51cabe9cfb325027136238a3b25d84f8e'],
  ] as const;

  test.each(oracles)('%s is byte-identical in the Rust port', (kind, sql, size, digest) => {
    const port = rust('adapters/postgres/control_plane.rs');
    const ingress = rust('adapters/control_plane_read_port.rs');
    expect(port).toContain(sql);
    expect(ingress).toContain(kind);
    expect(sha(sql)).toBe(digest);
    expect(sql.length).toBe(size);
    expect((sql.match(/\$\d/g) ?? []).length).toBe(1);
  });

  test('postgres.ts plans every object lock and inlines none', () => {
    const postgres = src('runtime/postgres.ts');
    for (const sql of [lockSql, unlockSql, xactSql]) expect(postgres).not.toContain(sql);
    for (const kind of ['runtime_rd_object_lock', 'runtime_rd_object_unlock', 'runtime_rd_object_xact_lock'])
      expect(postgres).toContain(`planRuntimeControlPlane('${kind}'`);
    expect(postgres).toContain('client.query(lockPlan.sql,[...lockPlan.values])');
    expect(postgres).toContain('client.query<{released:boolean}>(unlockPlan.sql,[...unlockPlan.values])');
    expect(postgres).toContain('this.pool.query(plan.sql,[...plan.values])');
    const client = src('native-runtime-control-plane.ts');
    for (const kind of ['runtime_rd_object_lock', 'runtime_rd_object_unlock', 'runtime_rd_object_xact_lock'])
      expect(client).toContain(kind);
  });

  test('the planned lock keeps the exact key bind and reply shape', async () => {
    reply({ data: { sql: lockSql, values: ['attachment-object:c:k'] } });
    expect(await planRuntimeControlPlane('runtime_rd_object_lock', ['attachment-object:c:k'], env())).toEqual({
      sql: lockSql,
      values: ['attachment-object:c:k'],
    });
    expect(observed.body).toBe(
      JSON.stringify({ kind: 'runtime_rd_object_lock', values: ['attachment-object:c:k'] }),
    );
  });
});

describe('runtime pair-key transaction lock family cut over to the native planner', () => {
  const pairLockSql = 'SELECT pg_advisory_lock(hashtext($1),hashtext($2))';
  const pairUnlockSql = 'SELECT pg_advisory_unlock(hashtext($1),hashtext($2)) released';
  const oracles = [
    ['runtime_rd_pair_lock', pairLockSql, 50, '2dbd2f0b999bdbcb04183c72ac5a56e464e87e58766a92440429048278430489'],
    ['runtime_rd_pair_unlock', pairUnlockSql, 61, '12a7fb9aea50f41132ebf24fd0a0a52cdb8725dd104c066b21086d0ecba86183'],
  ] as const;

  test.each(oracles)('%s is byte-identical in the Rust port', (kind, sql, size, digest) => {
    const port = rust('adapters/postgres/control_plane.rs');
    const ingress = rust('adapters/control_plane_read_port.rs');
    expect(port).toContain(sql);
    expect(ingress).toContain(kind);
    expect(sha(sql)).toBe(digest);
    expect(sql.length).toBe(size);
    expect((sql.match(/\$\d/g) ?? []).length).toBe(2);
  });

  test('postgres.ts plans both pair statements and inlines neither', () => {
    const postgres = src('runtime/postgres.ts');
    for (const sql of [pairLockSql, pairUnlockSql]) expect(postgres).not.toContain(sql);
    expect(postgres).toContain("planRuntimeControlPlane('runtime_rd_pair_lock',[lock.namespace,lock.key])");
    expect(postgres).toContain("planRuntimeControlPlane('runtime_rd_pair_unlock',[lock!.namespace,lock!.key])");
    expect(postgres).toContain('client.query(plan.sql,[...plan.values]);locked=true');
    expect(postgres).toContain('client.query(plan.sql,[...plan.values]);');
    const client = src('native-runtime-control-plane.ts');
    for (const kind of ['runtime_rd_pair_lock', 'runtime_rd_pair_unlock']) expect(client).toContain(kind);
  });

  test('a planned pair lock keeps namespace/key bind order', async () => {
    reply({ data: { sql: pairLockSql, values: ['transaction', 'aggregate-1'] } });
    expect(await planRuntimeControlPlane('runtime_rd_pair_lock', ['transaction', 'aggregate-1'], env())).toEqual({
      sql: pairLockSql,
      values: ['transaction', 'aggregate-1'],
    });
    expect(observed.body).toBe(
      JSON.stringify({ kind: 'runtime_rd_pair_lock', values: ['transaction', 'aggregate-1'] }),
    );
  });
});

describe('runtime migration advisory-lock family cut over to the native planner', () => {
  const lockSql = 'SELECT pg_advisory_lock(714928001)';
  const unlockSql = 'SELECT pg_advisory_unlock(714928001)';
  const oracles = [
    ['runtime_rd_migration_lock', lockSql, 34, '60698f8193884d5ba81ccadadf6db08300c3cfcb37c93f3f2d6e55e9288103a3'],
    ['runtime_rd_migration_unlock', unlockSql, 36, 'efbd4e23974b6945dc8e6102bc215bac8b9b572baaaa7af238c47be9553799c1'],
  ] as const;

  test.each(oracles)('%s is byte-identical in the Rust port', (kind, sql, size, digest) => {
    const port = rust('adapters/postgres/control_plane.rs');
    const ingress = rust('adapters/control_plane_read_port.rs');
    expect(port).toContain(sql);
    expect(ingress).toContain(kind);
    expect(sha(sql)).toBe(digest);
    expect(sql.length).toBe(size);
    expect(sql).not.toMatch(/\$\d|\?/);
  });

  test('migrations.ts plans both locks on the caller connection and inlines neither', () => {
    const migrations = src('runtime/migrations.ts');
    for (const sql of [lockSql, unlockSql]) expect(migrations).not.toContain(sql);
    expect(migrations).toContain('async function migrationLock(client: PoolClient)');
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_migration_lock')");
    expect(migrations).toContain("planRuntimeControlPlane('runtime_rd_migration_unlock')");
    expect(migrations).toContain('await migrationLock(client);');
    expect(migrations).toContain('await migrationUnlock(client).catch(() => {}); client.release();');
    const client = src('native-runtime-control-plane.ts');
    for (const kind of ['runtime_rd_migration_lock', 'runtime_rd_migration_unlock']) expect(client).toContain(kind);
  });

  test('the planned migration lock is bind-free', async () => {
    reply({ data: { sql: lockSql, values: [] } });
    expect(await planRuntimeControlPlane('runtime_rd_migration_lock', [], env())).toEqual({
      sql: lockSql,
      values: [],
    });
    expect(observed.body).toBe(
      JSON.stringify({ kind: 'runtime_rd_migration_lock', values: [] }),
    );
  });
});

describe('runtime lock-timeout session family cut over to the native planner', () => {
  const setSql = "SELECT set_config('lock_timeout','10s',false)";
  const restoreSql = "SELECT set_config('lock_timeout',$1,false)";
  const oracles = [
    ['runtime_rd_lock_timeout_set', setSql, 45, 'b9e9a6159c864803e689ef1c4c8ac7a92f84446c584321e8c642c439a7aca227', 0],
    ['runtime_rd_lock_timeout_restore', restoreSql, 42, '9d794c5838b4078ba06bd7092af9bb7803acce2e2d06a112f1cc0540e700c4a7', 1],
  ] as const;

  test.each(oracles)('%s is byte-identical in the Rust port', (kind, sql, size, digest, binds) => {
    const port = rust('adapters/postgres/control_plane.rs');
    const ingress = rust('adapters/control_plane_read_port.rs');
    expect(port).toContain(sql);
    expect(ingress).toContain(kind);
    expect(sha(sql)).toBe(digest);
    expect(sql.length).toBe(size);
    expect((sql.match(/\$\d/g) ?? []).length).toBe(binds);
  });

  test('postgres.ts plans both session settings on the pinned client and inlines neither', () => {
    const postgres = src('runtime/postgres.ts');
    for (const sql of [setSql, restoreSql]) expect(postgres).not.toContain(sql);
    expect(postgres).toContain("planRuntimeControlPlane('runtime_rd_lock_timeout_set')");
    expect(postgres).toContain("planRuntimeControlPlane('runtime_rd_lock_timeout_restore',[priorTimeout])");
    expect(postgres).toContain('client.query(timeoutPlan.sql,[...timeoutPlan.values])');
    expect(postgres).toContain('client.query(restorePlan.sql,[...restorePlan.values])');
    expect(postgres).toContain('}catch{discard=true;}');
    const client = src('native-runtime-control-plane.ts');
    for (const kind of ['runtime_rd_lock_timeout_set', 'runtime_rd_lock_timeout_restore'])
      expect(client).toContain(kind);
  });

  test('restore keeps the prior timeout bind and the health projection is unchanged', async () => {
    reply({ data: { sql: restoreSql, values: ['5s'] } });
    expect(await planRuntimeControlPlane('runtime_rd_lock_timeout_restore', ['5s'], env())).toEqual({
      sql: restoreSql,
      values: ['5s'],
    });
    expect(observed.body).toBe(
      JSON.stringify({ kind: 'runtime_rd_lock_timeout_restore', values: ['5s'] }),
    );
    expect(src('runtime/postgres.ts')).toContain("planRuntimeControlPlane('runtime_rd_runtime_health')");
  });
});

describe('runtime read-tail builders and report guards own a native include_str! contract', () => {
  const shapes = [
    ['holdingBindings', 'SELECT {columns} FROM holding_bindings{suffix}', 46,
      'd4da402d52732e8f9cd8e3543f184d434af504e4d6c77f701d80f6426a2212f6'],
    ['executiveGenerationJobs', 'SELECT {columns} FROM executive_generation_jobs{suffix}', 55,
      'e020849b356c816f1a8d7491299686617ac3ec1fa8d9174ef9ac4ac421d079f2'],
    ['runtimeHealth', 'SELECT {columns} FROM runtime_health{suffix}', 44,
      'eb435fb5a73703cdb575e7fe29099ce6c481b9911e5e1b3cac9531d798599dcd'],
    ['executiveReportShares', 'SELECT {columns} FROM executive_report_shares{suffix}', 53,
      '9f35b62c461ad16a8d831e8206fa10bb13c45904c8af698794810f9044ace1be'],
    ['executiveReportRevisions', 'SELECT {columns} FROM executive_report_revisions WHERE report_id=?{suffix}', 74,
      '63498e31e451b1227efcba1aeb279b75b5cde85d2412c999fb0bdfccf23bc0db'],
    ['executiveReports', 'SELECT {columns} FROM executive_reports{suffix}', 47,
      'bb2c4aaff57372836aba4c59297562bdec016709447ba16349b0f1df7b95ab45'],
  ] as const;

  test.each(shapes)('%s template is byte-identical in the native contract', (key, template, size, digest) => {
    const contract = tails();
    expect(contract[key]).toBe(template);
    expect(sha(contract[key]!)).toBe(digest);
    expect(contract[key]!.length).toBe(size);
    expect(contract[key]!.match(/\{columns\}/g)).toHaveLength(1);
    expect(contract[key]!.match(/\{suffix\}/g)).toHaveLength(1);
    expect(rust('adapters/read_tail.rs')).toContain('include_str!("read-tail-sources.json")');
    expect(rust('adapters/read_tail.rs')).toContain(`[serde(rename = "${key}")]`);
  });

  test('both report guards stay byte-exact with one and three binds', () => {
    const contract = tails();
    expect(contract.reportLock).toBe('SELECT id FROM executive_reports WHERE id=? FOR UPDATE');
    expect(sha(contract.reportLock!)).toBe('6bc60d98469950d7d7c62501f49dd1636875a600dbfd77e56d229ede29e35df7');
    expect(contract.reportLock!.length).toBe(54);
    expect(contract.reportLock!.match(/\?/g)).toHaveLength(1);
    expect(contract.reportLock!).toMatch(/FOR UPDATE$/);
    expect(contract.reportVersionGuard).toBe('EXISTS(SELECT 1 FROM executive_reports WHERE id=? AND owner_id=? AND version=?)');
    expect(sha(contract.reportVersionGuard!)).toBe('4c7f66216d0c97be6848e31c1b5a4cfd921e6886f00557346c346e076257a6d3');
    expect(contract.reportVersionGuard!.length).toBe(79);
    expect(contract.reportVersionGuard!.match(/\?/g)).toHaveLength(3);
    expect(contract.reportVersionGuard!).toMatch(/^EXISTS\(/);
  });

  test('the helper renders every closed family byte-identically and keeps $ binds', () => {
    expect(holdingBindingsSql('1', ' WHERE holding_id=$1')).toBe('SELECT 1 FROM holding_bindings WHERE holding_id=$1');
    expect(executiveReportsSql('*', ' WHERE id=?')).toBe('SELECT * FROM executive_reports WHERE id=?');
    expect(executiveReportSharesSql('id,version', ' WHERE report_id=?')).toBe(
      'SELECT id,version FROM executive_report_shares WHERE report_id=?',
    );
    expect(executiveReportRevisionsSql('version', ' ORDER BY version')).toBe(
      'SELECT version FROM executive_report_revisions WHERE report_id=? ORDER BY version',
    );
    expect(reportLockSql).toBe('SELECT id FROM executive_reports WHERE id=? FOR UPDATE');
    expect(reportVersionGuardSql).toBe('EXISTS(SELECT 1 FROM executive_reports WHERE id=? AND owner_id=? AND version=?)');
  });

  test('the TypeScript helper imports the contract and authors no statement text', () => {
    const helper = src('read-tail-sql.ts');
    for (const token of ['SELECT', 'INSERT', 'DELETE', 'UPDATE']) expect(helper).not.toContain(token);
    expect(helper).toContain('read-tail-sources.json');
    expect(helper).toContain('{columns}');
    expect(helper).toContain('{suffix}');
    const reports = src('executive/reports.ts');
    expect(reports).toContain('reportLockSql');
    expect(reports).toContain('reportVersionGuardSql');
    expect(reports).not.toContain('SELECT id FROM executive_reports WHERE id=? FOR UPDATE');
    expect(reports).not.toContain('EXISTS(SELECT 1 FROM executive_reports WHERE id=? AND owner_id=? AND version=?)');
  });

  test('the native module and public facade expose all frozen shapes and segments', () => {
    const native = rust('adapters/read_tail.rs');
    for (const field of shapes.map(([key]) => `[serde(rename = "${key}")]`)) expect(native).toContain(field);
    expect(native).not.toContain('[serde(rename = "executiveExternalTokens")]');
    expect(native).not.toContain('pub fn executive_external_tokens');
    const port = rust('public/read_tail.rs');
    for (const symbol of [
      'holding_bindings',
      'executive_generation_jobs',
      'runtime_health',
      'executive_report_shares',
      'executive_report_revisions',
      'executive_reports',
      'report_lock',
      'report_version_guard',
      'report_by_id_company',
      'report_share_by_recipient',
      'report_shares_by_report',
      'report_revisions_recent',
      'report_library_join',
      'report_by_id_version',
      'report_share_by_id_version',
      'report_revision_by_version',
      'report_shares_by_id',
      'report_shares_set',
      'report_share_for_user',
      'report_share_for_report_alias',
      'mcp_dashboard_head',
      'mcp_dashboard_tail',
    ]) expect(port).toContain(symbol);
    expect(port).not.toContain('executive_external_tokens');
  });

  test('the cross-owner dynamic metric-source builder delegates to the native endpoint', () => {
    // W274: adapters/executive/metric-sources facade deleted; the local
    // readMetricSources helper in adapters/executive/metrics.ts delegates.
    const metric = src('executive/metrics.ts');
    expect(selectCount(metric)).toBe(0);
    expect(metric).not.toContain('metricSourceQuery');
    expect(metric).toContain('async function readMetricSources(actor: WorkContext');
    expect(metric).toContain('nativeMetricSources(actor');
  });

  test('retirement:ts-statements records BEFORE=13 strictly lower to 0', () => {
    expect(kpi()).toBe(0);
    expect(kpi()).toBeLessThan(13);
  });
});

// Byte oracles captured from the retired inline TypeScript literals in
// adapters/executive/read-tail-r43.ts (BEFORE=3). The Projects cohort
// fragments now live in the native-bound read-tail-sources.json contract;
// the TypeScript module only substitutes closed aliases.
describe('runtime r43 Projects cohort fragments retired into the native contract', () => {
  const headOracle = 'SELECT 1 FROM staff_project_milestone_dependencies ';
  const ownerRendered = (alias: string) =>
    `(iam_same_person(${alias}.owner_user_id,?,${alias}.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=${alias}.id AND iam_same_person(member.user_id,?,${alias}.company_id)))`;
  const columnRendered = (project: string, user: string, member: string, id = 'id') =>
    `(${project}.owner_user_id=${user} OR EXISTS(SELECT 1 FROM staff_project_members ${member} WHERE ${member}.project_id=${project}.${id} AND ${member}.user_id=${user}))`;

  test('every fragment renders byte-identically and stays read-only', () => {
    expect(projectDependencyRowsHead).toBe(headOracle);
    expect(sha(projectDependencyRowsHead)).toBe('c3348fbe2111f6961de3efcceb6e4df9d03d537496a6ebc13a5edca0e40a6b54');
    expect(projectDependencyRowsHead.length).toBe(51);
    expect(projectDependencyRowsHead.match(/\?/g)).toBeNull();

    expect(projectOwnerOrMemberSql('p')).toBe(ownerRendered('p'));
    expect(sha(projectOwnerOrMemberSql('p'))).toBe('8321a7cee13a18db3be7ef767377c611df3a7d3c1e2e0a70f2ead39eff4b40af');
    expect(projectOwnerOrMemberSql('p').length).toBe(183);
    expect(projectOwnerOrMemberSql('p').match(/\?/g)).toHaveLength(2);
    expect(projectOwnerOrMemberSql('prj')).toBe(ownerRendered('prj'));

    expect(projectOwnerOrMemberColumnSql('p', '?', 'member')).toBe(columnRendered('p', '?', 'member'));
    expect(sha(projectOwnerOrMemberColumnSql('p', '?', 'member'))).toBe('917fad50d63f011e9da950463d91e579cb61bbc62a685f29c3f223444e07abc7');
    expect(projectOwnerOrMemberColumnSql('p', '?', 'member').length).toBe(123);
    expect(projectOwnerOrMemberColumnSql('p', '?', 'member').match(/\?/g)).toHaveLength(2);
    expect(projectOwnerOrMemberColumnSql('pr', 'a.user_id', 'pm', 'project_id'))
      .toBe(columnRendered('pr', 'a.user_id', 'pm', 'project_id'));

    for (const sql of [
      projectDependencyRowsHead,
      projectOwnerOrMemberSql('p'),
      projectOwnerOrMemberColumnSql('p', '?', 'member'),
    ]) readOnly(sql);
  });

  test('the native JSON contract owns the templates verbatim', () => {
    expect(tails().projectDependencyRowsHead).toBe(headOracle);
    expect(tails().projectOwnerOrMember)
      .toBe('(iam_same_person({alias}.owner_user_id,?,{alias}.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id={alias}.id AND iam_same_person(member.user_id,?,{alias}.company_id)))');
    expect(tails().projectOwnerOrMemberColumn)
      .toBe('({project}.owner_user_id={user} OR EXISTS(SELECT 1 FROM staff_project_members {member} WHERE {member}.project_id={project}.{id} AND {member}.user_id={user}))');
    expect(sha(tails().projectOwnerOrMember)).toBe('e47a405d4f07af5c0d57176f38ce1dd51479dcd3f67efaf1766c4a89f2cddde4');
    expect(sha(tails().projectOwnerOrMemberColumn)).toBe('17ef54d7037649e764b2297f55beb2170c0e4f878a9b1504ecaa1a92c7c340fc');
  });

  test('the TypeScript module authors no statement text and the cohort composes it', () => {
    const fragmentModule = src('executive/read-tail-r43.ts');
    expect(fragmentModule).not.toMatch(/SELECT |INSERT |DELETE |UPDATE /);
    expect(fragmentModule).toContain('read-tail-sources.json');
    const cohort = src('executive/executive-milestone-cohort.ts');
    expect(cohort).toContain('projectDependencyRowsHead');
    expect(cohort).toContain('projectOwnerOrMemberColumnSql');
    expect(cohort).toContain('projectOwnerOrMemberSql');
    expect(cohort).not.toMatch(/SELECT /);
  });

  test('the Rust port and public facade expose every frozen fragment', () => {
    const native = rust('adapters/read_tail.rs');
    expect(native).toContain('include_str!("read-tail-sources.json")');
    for (const [key, symbol] of [
      ['projectDependencyRowsHead', 'project_dependency_rows_head'],
      ['projectOwnerOrMember', 'project_owner_or_member'],
      ['projectOwnerOrMemberColumn', 'project_owner_or_member_column'],
    ] as const) {
      expect(native).toContain(`[serde(rename = "${key}")]`);
      expect(native).toContain(`pub fn ${symbol}()`);
    }
    const port = rust('public/read_tail.rs');
    for (const symbol of [
      'project_dependency_rows_head',
      'project_owner_or_member',
      'project_owner_or_member_column',
    ]) expect(port).toContain(symbol);
  });

  test('retirement:ts-statements records BEFORE=3 strictly lower to 0', () => {
    expect(kpi()).toBe(0);
    expect(kpi()).toBeLessThan(3);
  });
});

// Byte oracles rendered from the retired connections.ts literals at base
// cf56f52b: the external-token projection with the secret-hash suffix, the
// same projection with the active-token suffix, and holdingBindingsSql('slug',
// " WHERE holding_id=? AND status='active'"). The three statements now live
// verbatim in the native-bound read-tail-sources.json contract; the TS
// connection unit executes the frozen constants with the same binds.
describe('runtime next-read-family-1 executive connection reads', () => {
  const tokenColumns =
    'id,name,user_id,holding_id,company_id,assignment_id,assignment_version,role,assignment_scope_kind,assignment_scope_node_id,branch_id,department_id,scope_label,created_at,expires_at,revoked_at,last_used_at';
  const oracles = [
    [
      'executiveTokenByHash',
      `SELECT ${tokenColumns} FROM executive_external_tokens WHERE secret_hash=?`,
      '017c4913e5db97f2e940c0cb13bd758dbf4e7e79674bd5c0f5529d374a0fda06',
      262,
      1,
    ],
    [
      'executiveTokenActive',
      `SELECT ${tokenColumns} FROM executive_external_tokens WHERE id=? AND revoked_at IS NULL AND expires_at>?`,
      '86a96016438863a7a58ae6105694994c75073e685d21a073ab4b8f3e956ea7c2',
      293,
      2,
    ],
    [
      'executiveConnectionHoldingBinding',
      "SELECT slug FROM holding_bindings WHERE holding_id=? AND status='active'",
      '2cd2f1702f296d977908d7d70d6d37fef8c4cd25747fae968b65059bef2e2fb1',
      72,
      1,
    ],
  ] as const;

  test('the frozen constants render byte-identically and stay read-only', () => {
    expect(executiveTokenByHashSql).toBe(oracles[0][1]);
    expect(executiveTokenActiveSql).toBe(oracles[1][1]);
    expect(executiveConnectionHoldingBindingSql).toBe(oracles[2][1]);
    for (const sql of [executiveTokenByHashSql, executiveTokenActiveSql, executiveConnectionHoldingBindingSql])
      readOnly(sql);
  });

  test('every oracle is owned verbatim by the native JSON contract', () => {
    const contract = tails();
    for (const [key, sql, digest, length, bindCount] of oracles) {
      expect(contract[key], key).toBe(sql);
      expect(sha(sql), key).toBe(digest);
      expect(sql.length, key).toBe(length);
      expect((sql.match(/\?/g) ?? []).length, key).toBe(bindCount);
    }
    // The two token reads share one projection; only the predicate differs.
    expect(oracles[1][1].startsWith(oracles[0][1].slice(0, oracles[0][1].indexOf(' WHERE')))).toBe(true);
  });

  test('connections.ts executes the constants and authors no statement text', () => {
    const connections = src('executive/connections.ts');
    expect(connections).toContain('db.prepare(executiveTokenByHashSql).bind(facts.value1).first<TokenRow>()');
    expect(connections).toContain('db.prepare(executiveTokenActiveSql).bind(facts.value1, facts.value2).first<TokenRow>()');
    expect(connections).toContain('db.prepare(executiveConnectionHoldingBindingSql).bind(facts.value1).first<{');
    for (const oracle of oracles) expect(connections, oracle[1]).not.toContain(oracle[1]);
    expect(connections).not.toContain('tokenColumns');
    expect(connections).not.toContain('executiveExternalTokensSql(');
    expect(connections).not.toContain('holdingBindingsSql(');
    expect(connections).not.toMatch(/SELECT | WHERE secret_hash=|revoked_at IS NULL AND expires_at>/);
    // The read-only unit boundary is unchanged: no write port is introduced.
    expect(connections).toContain('this unit cannot write a token, audit or rate-limit row');
  });

  test('the Rust port and public facade expose every frozen statement', () => {
    const native = rust('adapters/read_tail.rs');
    expect(native).toContain('include_str!("read-tail-sources.json")');
    for (const [key] of oracles) expect(native).toContain(`[serde(rename = "${key}")]`);
    for (const symbol of ['executive_token_by_hash', 'executive_token_active', 'executive_connection_holding_binding'])
      expect(native).toContain(`pub fn ${symbol}()`);
    const port = rust('public/read_tail.rs');
    for (const symbol of ['executive_token_by_hash', 'executive_token_active', 'executive_connection_holding_binding'])
      expect(port).toContain(symbol);
  });

  test('the dead external-token builder is retired; live builders stay', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('executiveExternalTokensSql');
    expect(shared).toContain('holdingBindingsSql');
    expect(tails()).not.toHaveProperty('executiveExternalTokens');
    expect(tails().holdingBindings).toBe('SELECT {columns} FROM holding_bindings{suffix}');
    expect(shared).not.toMatch(/SELECT |INSERT |DELETE |UPDATE /);
  });

  test('retirement:ts-statements stays at 0', () => {
    expect(kpi()).toBe(0);
  });
});

// Byte oracles rendered from the retired jobs.ts builder calls at base
// 259a9e92: holdingBindingsSql('holding_id id,slug', " WHERE status='active'
// ORDER BY holding_id") (billing evidence scans),
// holdingBindingsSql('holding_id id,slug,display_name "displayName"', same
// suffix) (usage projection) and holdingBindingsSql('holding_id, slug,
// display_name', " WHERE holding_id=? AND status='active'") (legal sources).
// The three statements now live verbatim in the native-bound
// read-tail-sources.json contract; the TS jobs sweep executes the frozen
// constants with the same binds (0, 0, 1).
describe('runtime next-read-family-2 jobs holding-binding reads', () => {
  const oracles = [
    [
      'jobsActiveHoldingBindings',
      "SELECT holding_id id,slug FROM holding_bindings WHERE status='active' ORDER BY holding_id",
      '4a12045fe3c6bf79a1a4bf8c5f9d5336354fc47e886fe7b4648248bb5331a44f',
      89,
      0,
    ],
    [
      'jobsUsageHoldingBindings',
      'SELECT holding_id id,slug,display_name "displayName" FROM holding_bindings WHERE status=\'active\' ORDER BY holding_id',
      '9d2894e90c1c1eb303999aed52087e0e3204f6a08b9b418b0e92c0c88291a10d',
      116,
      0,
    ],
    [
      'jobsHoldingBindingById',
      "SELECT holding_id, slug, display_name FROM holding_bindings WHERE holding_id=? AND status='active'",
      '92fec4bf9457cc3c1975b5d2808f8c67fbf99359455fde4be6b7074b642f450b',
      98,
      1,
    ],
  ] as const;

  test('the frozen constants render byte-identically and stay read-only', () => {
    expect(jobsActiveHoldingBindingsSql).toBe(oracles[0][1]);
    expect(jobsUsageHoldingBindingsSql).toBe(oracles[1][1]);
    expect(jobsHoldingBindingByIdSql).toBe(oracles[2][1]);
    // The builder renders the same bytes the constants froze.
    expect(holdingBindingsSql('holding_id id,slug', " WHERE status='active' ORDER BY holding_id"))
      .toBe(jobsActiveHoldingBindingsSql);
    expect(holdingBindingsSql('holding_id id,slug,display_name "displayName"', " WHERE status='active' ORDER BY holding_id"))
      .toBe(jobsUsageHoldingBindingsSql);
    expect(holdingBindingsSql('holding_id, slug, display_name', " WHERE holding_id=? AND status='active'"))
      .toBe(jobsHoldingBindingByIdSql);
    for (const sql of [jobsActiveHoldingBindingsSql, jobsUsageHoldingBindingsSql, jobsHoldingBindingByIdSql])
      readOnly(sql);
  });

  test('every oracle is owned verbatim by the native JSON contract', () => {
    const contract = tails();
    for (const [key, sql, digest, length, bindCount] of oracles) {
      expect(contract[key], key).toBe(sql);
      expect(sha(sql), key).toBe(digest);
      expect(sql.length, key).toBe(length);
      expect((sql.match(/\?/g) ?? []).length, key).toBe(bindCount);
    }
    // The usage read extends the active id,slug projection with displayName.
    expect(oracles[1][1].startsWith('SELECT holding_id id,slug')).toBe(true);
  });

  test('jobs.ts executes the constants and authors no statement text', () => {
    const jobs = src('runtime/jobs.ts');
    expect(jobs).toContain('controlDb.prepare(jobsActiveHoldingBindingsSql)');
    expect(jobs).toContain('env.CONTROL_DB.prepare(jobsUsageHoldingBindingsSql)');
    expect(jobs).toContain('jobsHoldingBindingByIdSql,');
    for (const oracle of oracles) expect(jobs, oracle[1]).not.toContain(oracle[1]);
    expect(jobs).not.toContain('holdingBindingsSql(');
    expect(jobs).not.toContain("WHERE status='active' ORDER BY holding_id");
    expect(jobs).not.toContain("WHERE holding_id=? AND status='active'");
    // Holding isolation is unchanged: the by-id read still binds the slot id.
    expect(jobs).toContain(').bind(slot.id).first<{ holding_id: string; slug: string; display_name: string }>();');
  });

  test('the Rust port and public facade expose every frozen statement', () => {
    const native = rust('adapters/read_tail.rs');
    expect(native).toContain('include_str!("read-tail-sources.json")');
    for (const [key] of oracles) expect(native).toContain(`[serde(rename = "${key}")]`);
    for (const symbol of ['jobs_active_holding_bindings', 'jobs_usage_holding_bindings', 'jobs_holding_binding_by_id'])
      expect(native).toContain(`pub fn ${symbol}()`);
    const port = rust('public/read_tail.rs');
    for (const symbol of ['jobs_active_holding_bindings', 'jobs_usage_holding_bindings', 'jobs_holding_binding_by_id'])
      expect(port).toContain(symbol);
  });

  test('the generic holding-bindings builder is retained for its other caller', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).toContain('holdingBindingsSql');
    expect(tails().holdingBindings).toBe('SELECT {columns} FROM holding_bindings{suffix}');
    expect(src('platform-owner-projection-sources.ts')).toContain('holdingBindingsSql(');
    expect(shared).not.toMatch(/SELECT |INSERT |DELETE |UPDATE /);
  });

  test('retirement:ts-statements stays at 0', () => {
    expect(kpi()).toBe(0);
  });
});

// fam4: the dead external-token builder is retired and the fixed report
// suffixes move into the contract as named segments. Byte oracles are the
// retired inline literals; renders and bind order stay identical.
describe('runtime next-read-family-4 report suffix segments', () => {
  const segments = [
    ['reportByIdCompany', ' WHERE id=? AND company_id=?', 28, 2, reportByIdCompany],
    ['reportShareByRecipient', ' WHERE report_id=? AND company_id=? AND recipient_id=? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>?)', 118, 4, reportShareByRecipient],
    ['reportSharesByReport', ' WHERE report_id=? AND revoked_at IS NULL ORDER BY created_at', 61, 1, reportSharesByReport],
    ['reportRevisionsRecent', ' ORDER BY version DESC LIMIT 30', 31, 0, reportRevisionsRecent],
    ['reportLibraryJoin', ' r LEFT JOIN executive_report_shares s ON s.report_id=r.id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?) WHERE r.company_id=? AND ((r.owner_id=? AND ?=1) OR s.id IS NOT NULL) ORDER BY r.updated_at DESC LIMIT 200', 256, 5, reportLibraryJoin],
    ['reportByIdVersion', ' WHERE id=? AND version=?', 25, 2, reportByIdVersion],
    ['reportShareByIdVersion', ' WHERE id=? AND version=? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>?)', 89, 3, reportShareByIdVersion],
    ['reportRevisionByVersion', ' AND version=?', 14, 1, reportRevisionByVersion],
    ['reportSharesById', ' WHERE report_id=? AND revoked_at IS NULL ORDER BY id', 53, 1, reportSharesById],
    ['reportSharesSet', ' WHERE report_id=? AND revoked_at IS NULL', 41, 1, reportSharesSet],
    ['reportShareForUser', ' WHERE company_id=? AND recipient_id=? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>?) LIMIT 1', 110, 3, reportShareForUser],
    ['reportShareForReportAlias', ' s WHERE s.report_id=r.id AND s.company_id=r.company_id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?)', 146, 2, reportShareForReportAlias],
    ['mcpDashboardHead', ' r WHERE r.company_id=? AND r.id>?\n      AND (r.owner_id=? OR ', 62, 3, mcpDashboardHead],
    ['mcpDashboardTail', ')\n      ORDER BY r.id LIMIT ?', 29, 1, mcpDashboardTail],
  ] as const;

  test('every segment is owned verbatim by the contract and the helper', () => {
    const contract = tails();
    for (const [key, text, length, bindCount, exported] of segments) {
      expect(contract[key], key).toBe(text);
      expect(exported, key).toBe(text);
      expect(text.length, key).toBe(length);
      expect((text.match(/\?/g) ?? []).length, key).toBe(bindCount);
    }
    expect(contract).not.toHaveProperty('executiveExternalTokens');
  });

  test('segment renders stay byte-identical at every former call site', () => {
    expect(executiveReportsSql('*', reportByIdCompany)).toBe('SELECT * FROM executive_reports WHERE id=? AND company_id=?');
    expect(executiveReportSharesSql('*', reportShareByRecipient)).toBe('SELECT * FROM executive_report_shares WHERE report_id=? AND company_id=? AND recipient_id=? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>?)');
    expect(executiveReportSharesSql('*', reportSharesByReport)).toBe('SELECT * FROM executive_report_shares WHERE report_id=? AND revoked_at IS NULL ORDER BY created_at');
    expect(executiveReportRevisionsSql('version,created_at', reportRevisionsRecent)).toBe('SELECT version,created_at FROM executive_report_revisions WHERE report_id=? ORDER BY version DESC LIMIT 30');
    expect(executiveReportsSql('1', reportByIdVersion)).toBe('SELECT 1 FROM executive_reports WHERE id=? AND version=?');
    expect(executiveReportRevisionsSql('definition_json,filters_json', reportRevisionByVersion)).toBe('SELECT definition_json,filters_json FROM executive_report_revisions WHERE report_id=? AND version=?');
    expect(executiveReportSharesSql('1', reportShareForUser)).toBe('SELECT 1 FROM executive_report_shares WHERE company_id=? AND recipient_id=? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>?) LIMIT 1');
    const inner = executiveReportSharesSql('1', reportShareForReportAlias);
    expect(executiveReportsSql('r.id', mcpDashboardHead + inner + mcpDashboardTail)).toBe(
      'SELECT r.id FROM executive_reports r WHERE r.company_id=? AND r.id>?\n      AND (r.owner_id=? OR SELECT 1 FROM executive_report_shares s WHERE s.report_id=r.id AND s.company_id=r.company_id AND s.recipient_id=? AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>?))\n      ORDER BY r.id LIMIT ?',
    );
  });

  test('the three callers pass segments and keep their compositions', () => {
    const reports = src('executive/reports.ts');
    const access = src('executive/access.ts');
    const mcp = src('executive/mcp.ts');
    for (const [key, text] of segments) {
      expect(reports + access + mcp, key).toContain(key);
      expect(reports + access + mcp, key).not.toContain(text);
    }
    expect(reports).toContain('EXISTS(${executiveReportsSql(\'1\', reportByIdVersion)})');
    expect(reports).toContain('EXISTS(${executiveReportSharesSql(\'1\', reportShareByIdVersion)})');
    expect(reports).toContain("COALESCE((${executiveReportSharesSql(\"jsonb_agg(jsonb_build_object('id',id,'version',version) ORDER BY id)\", reportSharesSet)}),'[]'::jsonb)=?::jsonb");
    expect(access).toContain('executiveReportSharesSql(\'1\', reportShareForUser)');
    expect(mcp).toContain('mcpDashboardHead + executiveReportSharesSql(\'1\', reportShareForReportAlias) + mcpDashboardTail');
  });

  test('the dead builder is absent from helper, contract and Rust ports', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('executiveExternalTokensSql');
    expect(shared).not.toContain('executiveExternalTokens');
    const native = rust('adapters/read_tail.rs');
    const port = rust('public/read_tail.rs');
    expect(native).not.toContain('[serde(rename = "executiveExternalTokens")]');
    expect(native).not.toContain('pub fn executive_external_tokens');
    expect(port).not.toContain('executive_external_tokens');
    expect(port).not.toContain('executiveExternalTokens');
    for (const symbol of ['report_by_id_company', 'report_share_by_recipient', 'report_shares_by_report', 'report_revisions_recent', 'report_library_join', 'report_by_id_version', 'report_share_by_id_version', 'report_revision_by_version', 'report_shares_by_id', 'report_shares_set', 'report_share_for_user', 'report_share_for_report_alias', 'mcp_dashboard_head', 'mcp_dashboard_tail']) {
      expect(native, symbol).toContain(`pub fn ${symbol}()`);
      expect(port, symbol).toContain(symbol);
    }
    expect(shared).not.toMatch(/SELECT |INSERT |DELETE |UPDATE /);
  });

  test('retirement:ts-statements stays at 0', () => {
    expect(kpi()).toBe(0);
  });
});
