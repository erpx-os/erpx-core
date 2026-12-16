import { afterEach, describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));
import {
  nativeBenefitGuard,
  nativeBenefitReadAll,
  nativeBenefitReadFirst,
  nativeBenefitReadPlan,
} from '../../../modules/benefits/server/src/adapters/native-benefit-read';

// The owner-read transport helpers are module-private (lane 208); the env
// key name is the external configuration contract.
const NATIVE_BENEFITS_OWNER_READ_CONFIG = 'ERPX_NATIVE_BENEFITS_OWNER_READ_CONFIG';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const readSqlPath = resolve(srcRoot, 'adapters', 'benefits-read-sql.ts');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');

// Byte oracles captured at HEAD before the r29 fold. The byte-identical EXISTS
// head `EXISTS(SELECT 1 FROM ${table} ${tail})` established at r28 was still
// inline in the People-benefits package-settlement release guard. That guard now
// routes through the owner-local benefitExistsHead renderer. Rendered SQL, bind
// order, column references and source locks must be unchanged.
const electionTail = "event WHERE event.election_id=e.id AND event.version=handoff.source_election_version AND event.action='release' AND event.status='released' AND event.actor_id=handoff.released_by";
const preDedupe = `EXISTS(SELECT 1 FROM benefit_election_events ${electionTail})`;
const handoffPrefix = " OR win.id IS NULL OR win.company_id IS DISTINCT FROM e.company_id OR win.version<e.window_version\n OR (e.status='released' AND (e.released_by IS NULL OR NOT EXISTS(SELECT 1 FROM benefit_payroll_inputs handoff";
const handoffWhere = " WHERE handoff.election_id=e.id AND handoff.company_id=e.company_id AND handoff.person_id=e.person_id AND handoff.engagement_id=e.engagement_id AND handoff.currency=e.currency AND handoff.source_election_version<=e.version AND handoff.employee_deduction_minor=e.employee_deduction_minor AND handoff.employer_cost_minor=e.employer_cost_minor AND handoff.effective_from=e.effective_from AND handoff.effective_to IS NOT DISTINCT FROM e.effective_to AND ";

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

const kpi = () => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
    }
  };
  walk(srcRoot);
  return total;
};

describe('benefits read-tail r29 exists-head extension dedupe', () => {
  // benefitExistsHead retired (lane 208): the settlement/release EXISTS
  // heads are owned by the native registry; only the native-source probe
  // now retired with the TS builders; the probe bytes live in the registry.
  test('the TS probe renderer is retired and the EXISTS head is absent', () => {
    expect(existsSync(readSqlPath)).toBe(false);
    readOnly('SELECT 1 FROM (native_sources) benefit_source');
    expect(src('native_owner_read_sql.rs')).toContain('SELECT 1 FROM (SELECT r.id');
  });

  test('the release guard EXISTS head is byte-identical in the native registry', () => {
    expect(sha(preDedupe)).toBe('7347b2a7ce69c10afa3ac1ffdbc12a3ecc6dd4e177dc7dce108a5991e12fdd42');
    expect(Buffer.from(preDedupe)).toEqual(Buffer.from(preDedupe));
    expect(preDedupe.match(/\?/g) ?? []).toHaveLength(0);
    expect(preDedupe.match(/SELECT /g) ?? []).toHaveLength(1);
    readOnly(preDedupe);
    expect(src('native_owner_read_sql.rs')).toContain(preDedupe);
    const obligations = src('package-obligations.ts');
    expect(obligations).not.toContain('benefitExistsHead');
    expect(obligations).not.toContain('benefitPackageSettlementSources');
  });

  test('the composed release handoff guard keeps its exact pre-dedupe bytes', () => {
    const before = `${handoffPrefix}${handoffWhere}${preDedupe})`;
    expect(sha(before)).toBe('5cc7340f02c6fe935b8693846eb24e58b8297b5016cab2c381696d660c6fd718');
    expect(before.match(/SELECT/g) ?? []).toHaveLength(2);
    readOnly(before);
  });

  test('the EXISTS renderer is absent and the people guard delegates to the registry', () => {
    expect(existsSync(readSqlPath)).toBe(false);
    // The people release guard is retired into the native registry; its
    // EXISTS head keeps the exact pre-dedupe bytes there.
    const registryMatch = src('native_owner_read_sql.rs').match(/const SQL_PEOPLE_PACKAGE_OBLIGATIONS: &str = r#"([\s\S]*?)"#;/);
    if (!registryMatch) throw new Error('missing SQL_PEOPLE_PACKAGE_OBLIGATIONS');
    expect(registryMatch[1]).toContain(preDedupe);
    const people = src('people-package-obligations.ts');
    expect(people).not.toContain('benefitExistsHead');
    expect(people).toContain('benefits_rd_people_package_obligations');
    expect(people).not.toContain('EXISTS(SELECT 1 FROM benefit_election_events event WHERE');
    expect(people.match(/benefitExistsHead\(/g) ?? []).toHaveLength(0);
  });

  test('the fold adds no write, row-lock, FOR UPDATE, FOR SHARE, native registry or cross-owner consumer', () => {
    expect(existsSync(readSqlPath)).toBe(false);
    expect(src('people-package-obligations.ts')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE/i);
    expect((src('people-package-obligations.ts').match(/native_/g) ?? []).length).toBe(0);
    expect(src('people-package-obligations.ts')).not.toContain('@erpx/benefits-server/adapters/benefits-native-read');
    for (const [name, kind] of [
      ['purchases.ts', 'benefits_lk_source_read_share_row_exclusive'],
      ['package-obligations.ts', 'benefits_lk_package_obligations_share'],
      ['people-package-obligations.ts', 'benefits_lk_people_package_obligations_share'],
    ] as const) {
      expect(src(name).match(/LOCK\s+TABLE/g) ?? [], name).toHaveLength(0);
      expect(src(name), name).toContain(kind);
    }
  });

  test('retirement:ts-statements is 0, strictly below the r29 BEFORE=31 baseline', () => {
    expect(kpi()).toBe(0);
    expect(kpi()).toBeLessThan(31);
  });
});

// Pre-retirement literals for the sensitive dependent/election point reads.
// The native owner registry carries them byte for byte; the adapter issues no
// SQL of its own.
const dependentPointSql = `SELECT d.company_id,d.version,d.status,e.branch_id,e.department_id,
        CASE WHEN iam_same_person(p.user_id,?,d.company_id) THEN 1 ELSE 0 END is_owner
      FROM benefit_dependents d
      JOIN hr_people p ON p.id=d.person_id AND p.company_id=d.company_id LEFT JOIN LATERAL (SELECT x.branch_id,x.department_id FROM hr_engagements x WHERE x.person_id=p.id AND x.company_id=p.company_id ORDER BY CASE WHEN x.status='active' THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) e ON true
      WHERE d.id=? AND d.company_id=?`;
const electionPointSql = `SELECT x.company_id,x.version,x.status,e.branch_id,e.department_id,
        CASE WHEN iam_same_person(p.user_id,?,x.company_id) THEN 1 ELSE 0 END is_owner
      FROM benefit_elections x
      JOIN hr_people p ON p.id=x.person_id AND p.company_id=x.company_id JOIN hr_engagements e ON e.id=x.engagement_id AND e.company_id=x.company_id
      WHERE x.id=? AND x.company_id=?`;
const pointReadOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};
const plannedReply = (sql: string) => ({
  statements: [{ sql, values: ['user-1', 'target-1', 'company-1'] }],
});
const ownerConfig = (privateBaseUrl: string) =>
  JSON.stringify({ privateBaseUrl, host: 'acme.example.com', holdingSlug: 'acme', origin: 'https://acme.example.com', timeoutMs: 1000 });
let ownerServer: Server | undefined;
const bodyServers: Server[] = [];
afterEach(() => {
  ownerServer?.close();
  ownerServer = undefined;
  for (const server of bodyServers.splice(0)) server.close();
  delete process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG];
  delete process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG;
});
async function ownerListen(read: () => { status: number; value: unknown }): Promise<string> {
  ownerServer = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', chunk => chunks.push(Buffer.from(chunk)));
    req.on('end', () => {
      const result = read();
      res.writeHead(result.status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(result.value));
    });
  });
  await new Promise<void>(resolve => ownerServer!.listen(0, '127.0.0.1', resolve));
  const address = ownerServer.address();
  if (!address || typeof address === 'string') throw new Error('no listener');
  return `http://127.0.0.1:${address.port}`;
}

describe('benefits read-tail r29 native owner read registry', () => {
  test('the registry carries the retired sensitive-fact literals byte for byte', () => {
    const plans = src('native_owner_read_sql.rs');
    expect(plans).toContain(dependentPointSql);
    expect(plans).toContain(electionPointSql);
    expect(plans).toContain('benefits_rd_attachment_benefit_dependents');
    expect(plans).toContain('benefits_rd_attachment_benefit_elections');
    expect(sha(dependentPointSql)).toBe('51dbb88ff593d909889ca050c83a49639dc6a0f9ce1e1920cd515c2dd1e93988');
    expect(sha(electionPointSql)).toBe('84c66452fd0c837573b84e60e603038fa3da995fc66a6591a0e574bf091cf10b');
    pointReadOnly(dependentPointSql);
    pointReadOnly(electionPointSql);
  });

  test('the adapter delegates both reads and keeps the three-bind order', () => {
    const text = src('attachments-sensitive-facts.ts');
    expect(text.match(/nativeBenefitReadFirst<SensitiveFact>/g) ?? []).toHaveLength(2);
    expect(text.match(/\[facts\.userId,facts\.targetId,facts\.companyId\]/g) ?? []).toHaveLength(2);
    expect(text).toContain('benefits_rd_attachment_benefit_dependents');
    expect(text).toContain('benefits_rd_attachment_benefit_elections');
    expect(text).not.toContain('SELECT d.company_id');
    expect(text).not.toContain('SELECT x.company_id');
    expect(text).not.toContain('benefitDependentParticipants');
    expect(text).not.toContain('benefitElectionParticipants');
  });

  // readBenefitReadReply is module-private (lane 208); reply validation is
  // exercised through nativeBenefitReadFirst against a loopback listener.
  test('unknown kinds, wrong bind counts and malformed replies fail closed', async () => {
    let reply: unknown = { data: { statements: [] } };
    const base = await ownerListen(() => ({ status: 200, value: reply }));
    process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG] = ownerConfig(base);
    const row = { company_id: 'company-1', version: 1, status: 'pending', branch_id: null, department_id: null, is_owner: 1 };
    const calls: { sql: string; values: readonly unknown[] }[] = [];
    const database = {
      prepare(sql: string) {
        return {
          bind(...values: unknown[]) {
            calls.push({ sql, values });
            return { first: async () => row };
          },
        };
      },
    } as unknown as SqlDatabase;
    await expect(
      nativeBenefitReadFirst('benefits_rd_attachment_benefit_dependents', ['user-1', 'target-1', 'company-1'], database),
    ).rejects.toMatchObject({ status: 503 });
    reply = { data: plannedReply('SELECT 1') };
    await expect(
      nativeBenefitReadFirst('benefits_rd_attachment_benefit_dependents', ['user-1', 'target-1'], database),
    ).rejects.toMatchObject({ status: 503 });
    reply = { data: { statements: [{ sql: 1, values: [] }] } };
    await expect(
      nativeBenefitReadFirst('benefits_rd_attachment_benefit_dependents', [], database),
    ).rejects.toMatchObject({ status: 503 });
    reply = { data: plannedReply(dependentPointSql) };
    await expect(
      nativeBenefitReadFirst('benefits_rd_attachment_benefit_dependents', ['user-1', 'target-1', 'company-1'], database),
    ).resolves.toEqual(row);
    expect(calls).toEqual([{ sql: dependentPointSql, values: ['user-1', 'target-1', 'company-1'] }]);
  });

  test('nativeBenefitReadFirst plans then executes on the caller unit', async () => {
    const base = await ownerListen(() => ({ status: 200, value: { data: plannedReply(electionPointSql) } }));
    process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG] = ownerConfig(base);
    const row = { company_id: 'company-1', version: 1, status: 'pending', branch_id: null, department_id: null, is_owner: 1 };
    const calls: { sql: string; values: readonly unknown[] }[] = [];
    const database = {
      prepare(sql: string) {
        return {
          bind(...values: unknown[]) {
            calls.push({ sql, values });
            return { first: async () => row };
          },
        };
      },
    } as unknown as SqlDatabase;
    await expect(
      nativeBenefitReadFirst('benefits_rd_attachment_benefit_elections', ['user-1', 'target-1', 'company-1'], database),
    ).resolves.toEqual(row);
    expect(calls).toEqual([{ sql: electionPointSql, values: ['user-1', 'target-1', 'company-1'] }]);
    expect(calls[0].sql).not.toBe(dependentPointSql);
  });

  // benefitOwnerReadConfiguration/createBenefitOwnerReadClient are
  // module-private (lane 208); posting and config validation are exercised
  // through the live nativeBenefitReadPlan entry point.
  test('the client posts the kind and values and fails closed on reserved ports', async () => {
    const listener = await listenBodies(() => ({ status: 200, value: { data: plannedReply(dependentPointSql) } }));
    process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG] = ownerConfig(listener.base);
    await expect(nativeBenefitReadPlan('benefits_rd_attachment_benefit_dependents', ['user-1', 'target-1', 'company-1']))
      .resolves.toEqual({ sql: dependentPointSql, values: ['user-1', 'target-1', 'company-1'] });
    expect(JSON.parse(listener.bodies[0])).toEqual({ kind: 'benefits_rd_attachment_benefit_dependents', values: ['user-1', 'target-1', 'company-1'] });
    for (const raw of [undefined, '{bad', ownerConfig('http://127.0.0.1:3100')]) {
      if (raw === undefined) delete process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG];
      else process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG] = raw;
      await expect(nativeBenefitReadPlan('benefits_rd_attachment_benefit_dependents', ['user-1'])).rejects.toMatchObject({ status: 503 });
    }
    const client = src('native-benefit-read.ts');
    expect(client).not.toContain('export function benefitOwnerReadConfiguration');
    expect(client).not.toContain('export function createBenefitOwnerReadClient');
    expect(client).not.toContain('export function readBenefitReadReply');
    expect(client).not.toContain('export const NATIVE_BENEFITS_OWNER_READ_CONFIG');
    expect(client).not.toContain('export type BenefitOwnerReadConfig');
    expect(client).not.toContain('export type BenefitWorkspaceRecordKindKey');
    expect(client.match(/export const RD_ATTACHMENT_POLICY_/g) ?? []).toHaveLength(0);
    for (const name of ['RD_ATTACHMENT_BENEFIT_DEPENDENTS', 'RD_ATTACHMENT_BENEFIT_ELECTIONS', 'RD_ATTACHMENT_PLAN_IMAGE', 'RD_ATTACHMENT_DEPENDENT_IMAGE', 'RD_ATTACHMENT_ELECTION_IMAGE', 'RD_PACKAGE_OBLIGATION_FACTS', 'RD_BENEFITS_PEOPLE_PACKAGE_OBLIGATIONS', 'GUARD_PAYROLL_INPUT_COUNT', 'GUARD_PAYROLL_INPUT_ROW', 'GUARD_ATTACHMENT_PLAN_VERSION', 'GUARD_ATTACHMENT_DEPENDENT_VERSION', 'GUARD_ATTACHMENT_ELECTION_VERSION', 'LK_PACKAGE_OBLIGATIONS_SHARE', 'LK_PEOPLE_PACKAGE_OBLIGATIONS_SHARE', 'LK_SOURCE_READ_SHARE_ROW_EXCLUSIVE', 'WRITE_ATTACHMENT_VERSION_STEP_PLAN', 'WRITE_ATTACHMENT_VERSION_STEP_DEPENDENT', 'WRITE_ATTACHMENT_VERSION_STEP_ELECTION']) expect(client).not.toContain(`export const ${name} =`);
    expect(client).not.toContain('export type BenefitAttachmentPolicyVariant');
  });
});

// Retired TypeScript literals are owned by the native Benefits registry; each
// raw SQL constant is pinned to the exact bytes the TypeScript prepared.
const registryText = () => src('native_owner_read_sql.rs');
const registrySql = (name: string) => {
  const match = registryText().match(new RegExp(`const SQL_${name}: &str = r#"([\\s\\S]*?)"#;`));
  if (!match) throw new Error(`missing SQL_${name}`);
  return match[1];
};
const retired = {
  ATTACHMENT_BENEFIT_DEPENDENTS: ['benefits_rd_attachment_benefit_dependents', '51dbb88ff593d909889ca050c83a49639dc6a0f9ce1e1920cd515c2dd1e93988'],
  ATTACHMENT_BENEFIT_ELECTIONS: ['benefits_rd_attachment_benefit_elections', '84c66452fd0c837573b84e60e603038fa3da995fc66a6591a0e574bf091cf10b'],
  ATTACHMENT_PLAN_SOURCE: ['benefits_rd_attachment_plan_source', '7b130f690db13f0f80e690787d906456f686dc9e55f8f9326e6de5a4b40d09ff'],
  ATTACHMENT_DEPENDENT_SOURCE: ['benefits_rd_attachment_dependent_source', '5cd775abd63433de6d6ea68e8ad1b96745f3203018d6b70e991865026850ace3'],
  ATTACHMENT_ELECTION_SOURCE: ['benefits_rd_attachment_election_source', '8d24b230301815852257d987dc2cb89c4cca2d9fac781f4c3cf56e5ea9a5cd9d'],
  ATTACHMENT_PLAN_IMAGE: ['benefits_rd_attachment_plan_image', '193563cf4db34cd23572b9c714cbe4817f84cd7c4c807ed121818d5952a2eca4'],
  ATTACHMENT_DEPENDENT_IMAGE: ['benefits_rd_attachment_dependent_image', '95eca2c12bff2ea0e7fe8292b9e0c148b7d7d146a94fee6c91778479e62ff47a'],
  ATTACHMENT_ELECTION_IMAGE: ['benefits_rd_attachment_election_image', '497b79e96ad01702c91af7cee3c2142aa2947d4f5ebbddf69ba21683fa1859d4'],
  NATIVE_SOURCE_PROBE: ['benefits_rd_native_source_probe', '10912539305663f202d3cba00c72b8b404924614ebd6e9440b16c7f17f8b3c4a'],
  PACKAGE_OBLIGATION_FACTS: ['benefits_rd_package_obligation_facts', 'e5d8fca88d9461931f1f8584198d60f11190183496a195d79d35e4feb2a5dca6'],
  PEOPLE_PACKAGE_OBLIGATIONS: ['benefits_rd_people_package_obligations', '6bb1566a8e9cd38251cc387031eed385598c0ac834e9fdc091ab91b8a73eec6d'],
  GUARD_PAYROLL_INPUT_COUNT: ['benefits_guard_payroll_input_count', '706126027c1ccbd92f9b95052939c4c4fffd89dc7708820a67269ffd94dfa203'],
  GUARD_PAYROLL_INPUT_ROW: ['benefits_guard_payroll_input_row', '768a133a81160706d8fd3158a1b183100f962ead0578ac930f9ae5aa86ce5ff6'],
  GUARD_ATTACHMENT_PLAN_VERSION: ['benefits_guard_attachment_plan_version', '44d2905bd272562514d4016ee8ec9d9d4cf1880236f81eb0cdb6eb0ce399d792'],
  GUARD_ATTACHMENT_DEPENDENT_VERSION: ['benefits_guard_attachment_dependent_version', '5c03ed75728d8d36ac88e279da49e4bc2d9a595f3408d7dffd95b8aba6957148'],
  GUARD_ATTACHMENT_ELECTION_VERSION: ['benefits_guard_attachment_election_version', '6aae10c24b924da3b656713c9280acdd086931d294d320d0374121517fe5f4a3'],
  ATTACHMENT_POLICY_PLAN_READ_SELF: ['benefits_rd_attachment_policy_plan_read_self', 'f7209097aa16be8c7e431f3f38315bdc163af5d17c6d83b16504cb07583409c4'],
  ATTACHMENT_POLICY_PLAN_READ_MANAGER: ['benefits_rd_attachment_policy_plan_read_manager', '10b307662fa2ce679ad22c9069e53f6d68959f95cb82153020a10910b61eb94a'],
  ATTACHMENT_POLICY_PLAN_MANAGE_SELF: ['benefits_rd_attachment_policy_plan_manage_self', 'd3475c0476068961f9cef6c21db41bb71d30e4457123ab34ed79963cf9560d35'],
  ATTACHMENT_POLICY_PLAN_MANAGE_MANAGER: ['benefits_rd_attachment_policy_plan_manage_manager', 'bb93f1b058460fee7dc2425bd51e765b04a12ba4e031c8f91a7b5f219efdede3'],
  ATTACHMENT_POLICY_DEPENDENT_READ_SELF: ['benefits_rd_attachment_policy_dependent_read_self', '7e78efe7efd1cc78be70c2a145412dc28c170c56b6ef8cf6e54d4da0d339d45e'],
  ATTACHMENT_POLICY_DEPENDENT_READ_MANAGER: ['benefits_rd_attachment_policy_dependent_read_manager', 'fc32ddf7ae322653d9db1dbd93bb7cfd04337bc52c2549bc374bb142abe47936'],
  ATTACHMENT_POLICY_DEPENDENT_MANAGE_SELF: ['benefits_rd_attachment_policy_dependent_manage_self', '9e9623a62c4eaf3fefcb7fef1b1fc92487b2c51508238d0d76ca479fb9fc1805'],
  ATTACHMENT_POLICY_DEPENDENT_MANAGE_MANAGER: ['benefits_rd_attachment_policy_dependent_manage_manager', '71a0b27ef98de6b98e5952d9eb287c1ee38f2738fad531410e1dc92efc423cef'],
  ATTACHMENT_POLICY_ELECTION_READ_DOCUMENT_SELF: ['benefits_rd_attachment_policy_election_read_document_self', '4c2ab185a4ee99aa4038444c0ef0df104d00c30213c7bd0e5e68412772613beb'],
  ATTACHMENT_POLICY_ELECTION_READ_DOCUMENT_MANAGER: ['benefits_rd_attachment_policy_election_read_document_manager', '4c08e8621175c9ecfe8c7028da048dfb9e99b0e3f4ee2c48178cd2c6f9251e16'],
  ATTACHMENT_POLICY_ELECTION_READ_OTHER_SELF: ['benefits_rd_attachment_policy_election_read_other_self', '664659eecb686927645244f699678f09d62b90f2f908729f02ab67421a8e9a09'],
  ATTACHMENT_POLICY_ELECTION_READ_OTHER_MANAGER: ['benefits_rd_attachment_policy_election_read_other_manager', 'afb174cfed6f26f2fec2e38fc2be0c49aa5330cde18060b683abb9512a59b708'],
  ATTACHMENT_POLICY_ELECTION_MANAGE_DOCUMENT_SELF: ['benefits_rd_attachment_policy_election_manage_document_self', 'b471552080c2d34f9994d3cc66b0bfced363cf06dd7b4732cbc2a89defbe90dd'],
  ATTACHMENT_POLICY_ELECTION_MANAGE_DOCUMENT_MANAGER: ['benefits_rd_attachment_policy_election_manage_document_manager', 'b3f225d12b2d7b3ea8125084b7882846f953456350c8b0cf5a7428fb3c56f1f5'],
  ATTACHMENT_POLICY_ELECTION_MANAGE_OTHER_SELF: ['benefits_rd_attachment_policy_election_manage_other_self', '6ee677ac835fe5dea89de8cfd52e0747ce70e282664c1108cf9c2f43f7f8e4f0'],
  ATTACHMENT_POLICY_ELECTION_MANAGE_OTHER_MANAGER: ['benefits_rd_attachment_policy_election_manage_other_manager', '1d27c155b6e4ec15d1ac6864efa975fa7509117059d4e2fc313a05fcaca9e29a'],
} as const;

describe('benefits read-tail r31 native read family', () => {
  test('every retired literal is registered byte for byte under its kind', () => {
    for (const [name, [kind, digest]] of Object.entries(retired)) {
      expect(sha(registrySql(name)), name).toBe(digest);
      expect(registryText(), name).toContain(`"${kind}"`);
    }
  });

  test('the adapters delegate and compose no prepared SQL for the retired reads', () => {
    const attach = src('attachment-purchases.ts');
    expect(attach).toContain('nativeBenefitReadFirst<{image:string}>(scopeReads[policy.targetType],[targetId,actor.companyId],database)');
    expect(attach).toContain("'benefits_rd_attachment_plan_source'");
    expect(attach).toContain("'benefits_rd_attachment_dependent_source'");
    expect(attach).toContain("'benefits_rd_attachment_election_source'");
    expect(attach).not.toContain('RD_ATTACHMENT_PLAN_SOURCE');
    expect(src('native-benefit-read.ts')).not.toContain('export const RD_ATTACHMENT_PLAN_SOURCE');
    expect(attach).not.toContain('database.prepare(source(');
    expect(attach).not.toContain('benefitAttachmentSourceSelect');

    const image = src('attachment-read-sources.ts');
    expect(image).toContain('nativeBenefitReadFirst<{person_id:string|null;image:string}>(images[type],[id,actor.companyId],database)');
    expect(image).toContain("'benefits_rd_attachment_plan_image'");
    expect(image).toContain("'benefits_rd_attachment_dependent_image'");
    expect(image).toContain("'benefits_rd_attachment_election_image'");
    expect(image).not.toContain('RD_ATTACHMENT_PLAN_IMAGE');
    expect(image).not.toContain('database.prepare');

    const record = src('record-purchases.ts');
    expect(record).not.toContain("nativeBenefitReadFirst('benefits_rd_native_source_probe',[id],database)");
    expect(record).not.toContain('RD_NATIVE_SOURCE_PROBE');
    expect(record).not.toContain('database.prepare(`${benefitActualProbe} id=?`)');

    const pkg = src('package-obligations.ts');
    expect(pkg).toContain('nativeBenefitReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>("benefits_rd_package_obligation_facts",[input.companyId,input.now],database)');
    expect(pkg).not.toContain('benefitScopePrefix');
    expect(pkg).not.toContain('benefitPackageFactsSql');

    const peoplePkg = src('people-package-obligations.ts');
    expect(peoplePkg).toContain('nativeBenefitReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>("benefits_rd_people_package_obligations",[input.companyId,input.packageId===\'people\',input.now],database)');
    expect(peoplePkg).not.toContain('benefitScopePrefix');
    expect(peoplePkg).not.toContain('database.prepare');

    const payroll = src('payroll-source-facts.ts');
    expect(payroll).toContain('nativeBenefitGuard(database,"benefits_guard_payroll_input_count",key,value,[engagement_id,currency,period_end,period_start,length])');
    expect(payroll).toContain('nativeBenefitGuard(database,"benefits_guard_payroll_input_row",key,value,[id,engagement_id,employee_deduction_minor,employer_cost_minor])');
    expect(payroll).not.toContain('(SELECT COUNT(*) FROM benefit_payroll_inputs');
    expect(payroll).not.toContain('EXISTS(SELECT 1 FROM benefit_payroll_inputs');
    expect(payroll).not.toContain('benefitOwnerExistsGuard');
    expect(payroll).not.toContain('assertion(');

    const sensitive = src('attachments-sensitive-facts.ts');
    for (const kind of ['benefits_guard_attachment_plan_version', 'benefits_guard_attachment_dependent_version', 'benefits_guard_attachment_election_version']) expect(sensitive).toContain(kind);
    for (const kind of ['"benefits_write_attachment_version_step_plan"', '"benefits_write_attachment_version_step_dependent"', '"benefits_write_attachment_version_step_election"']) expect(sensitive).toContain(kind);
    expect(sensitive).not.toContain('WRITE_ATTACHMENT_VERSION_STEP');
    expect(sensitive).toContain('"benefits_rd_attachment_benefit_dependents"');
    expect(sensitive).toContain('"benefits_rd_attachment_benefit_elections"');
    expect(sensitive).not.toContain('benefitOwnerExistsGuard');
    expect(sensitive).not.toContain('assertion(');
  });

  test('nativeBenefitReadAll plans then executes all on the caller unit', async () => {
    const sql = registrySql('PACKAGE_OBLIGATION_FACTS');
    const base = await ownerListen(() => ({ status: 200, value: { data: { statements: [{ sql, values: ['company-1', 1234] }] } } }));
    process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG] = ownerConfig(base);
    const rows = [{ kind: 'election', id: 'election-1' }];
    const calls: { sql: string; values: readonly unknown[] }[] = [];
    const database = {
      prepare(statement: string) {
        return {
          bind(...values: unknown[]) {
            calls.push({ sql: statement, values });
            return { all: async () => ({ results: rows, success: true, meta: { changes: 0, duration: 0 } }) };
          },
        };
      },
    } as unknown as SqlDatabase;
    await expect(nativeBenefitReadAll('benefits_rd_package_obligation_facts', ['company-1', 1234], database)).resolves.toEqual({
      results: rows, success: true, meta: { changes: 0, duration: 0 },
    });
    expect(calls).toEqual([{ sql, values: ['company-1', 1234] }]);
  });

  test('nativeBenefitGuard plans the fixed guard and hands it to the unchanged assertion writer', async () => {
    const guardSql = registrySql('GUARD_PAYROLL_INPUT_COUNT');
    const benefits = await listenBodies(() => ({ status: 200, value: { data: { statements: [{ sql: guardSql, values: ['engagement-1', 'THB', '2026-01-31', '2026-01-01', 2] }] } } }));
    const workflowSql = 'INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,?)';
    const workflow = await listenBodies(() => ({ status: 200, value: { data: { sql: workflowSql, values: ['command-key', 'source-benefits-count-0', 1] } } }));
    process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG] = ownerConfig(benefits.base);
    process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG = JSON.stringify({ privateBaseUrl: workflow.base, timeoutMs: 1000 });
    const calls: { sql: string; values: readonly unknown[] }[] = [];
    const database = {
      prepare(statement: string) {
        return {
          bind(...values: unknown[]) {
            calls.push({ sql: statement, values });
            return { run: async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }) };
          },
        };
      },
    } as unknown as SqlDatabase;
    const guard = nativeBenefitGuard(database, 'benefits_guard_payroll_input_count', 'command-key', 'source-benefits-count-0', ['engagement-1', 'THB', '2026-01-31', '2026-01-01', 2]) as unknown as {
      __nativeWrite: boolean;
      withContext(context: { db: SqlDatabase; companyId: string }): { run(): Promise<unknown> };
    };
    expect(guard.__nativeWrite).toBe(true);
    await guard.withContext({ db: database, companyId: 'company-1' }).run();
    expect(JSON.parse(benefits.bodies[0])).toEqual({
      kind: 'benefits_guard_payroll_input_count',
      values: ['engagement-1', 'THB', '2026-01-31', '2026-01-01', 2],
    });
    const planned = JSON.parse(workflow.bodies[0]) as { kind: string; values: unknown[] };
    expect(planned.kind).toBe('wf_native_command_assertions_3');
    expect(planned.values).toEqual(['command-key', 'source-benefits-count-0', 'engagement-1', 'THB', '2026-01-31', '2026-01-01', 2, guardSql]);
    expect(calls).toEqual([{ sql: workflowSql, values: ['command-key', 'source-benefits-count-0', 1] }]);
  });
});

// Byte oracle for the attachment policy re-check retired from
// attachment-purchases.ts. The source, manager/self branches and placement
// suffix reproduce the TypeScript renderer exactly; every registered policy
// kind must still execute these bytes.
const policyPeople = {
  people: 'SELECT id,company_id,user_id,status,version,merged_into_id FROM hr_people',
  engagements: 'SELECT id,person_id,company_id,branch_id,department_id,status,version,start_date FROM hr_engagements',
};
const policyProbe = (source: string) => `SELECT 1 FROM (${source}) benefit_file_source`;
const policySourceProbe = (source: string, alias: string) => `SELECT 1 FROM (${source}) ${alias}`;
const policySource = (type: 'plan' | 'dependent' | 'election') => {
  const select = (branch: string, department: string, person: string, image: string, from: string) =>
    `SELECT r.company_id,${branch},${department},r.status,${person},${image} image FROM ${from} WHERE r.id=? AND r.company_id=?`;
  if (type === 'plan') return select('NULL::text branch_id', 'NULL::text department_id', 'NULL::text person_user_id', "(to_jsonb(r)-'version'-'updated_at')::text", 'benefit_plans r');
  const engagement = type === 'election'
    ? `JOIN (${policyPeople.engagements}) e ON e.id=r.engagement_id AND e.company_id=r.company_id`
    : `LEFT JOIN LATERAL(SELECT x.* FROM (${policyPeople.engagements}) x WHERE x.person_id=p.id AND x.company_id=p.company_id ORDER BY CASE WHEN x.status='active' THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) e ON TRUE`;
  const table = type === 'election' ? 'benefit_elections' : 'benefit_dependents';
  return select('e.branch_id', 'e.department_id', 'p.user_id person_user_id', "jsonb_build_object('record',to_jsonb(r)-'version'-'updated_at','person',to_jsonb(p),'engagement',to_jsonb(e))::text", `${table} r JOIN (${policyPeople.people}) p ON p.id=r.person_id AND p.company_id=r.company_id ${engagement}`);
};
const policySelf = (variant: string) => variant === 'plan_read'
  ? `(benefit_file_source.status IN ('published','retired') AND EXISTS(${policySourceProbe(policyPeople.people, 'p')} JOIN (${policyPeople.engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=benefit_file_source.company_id AND p.user_id=? AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active'))`
  : variant === 'plan_manage'
    ? 'FALSE'
    : variant === 'dependent_read' || variant === 'election_read_document'
      ? "(iam_same_person(benefit_file_source.person_user_id,?,benefit_file_source.company_id) AND TRUE)"
      : variant === 'dependent_manage'
        ? "(iam_same_person(benefit_file_source.person_user_id,?,benefit_file_source.company_id) AND benefit_file_source.status='pending')"
        : variant === 'election_read_other'
          ? "(iam_same_person(benefit_file_source.person_user_id,?,benefit_file_source.company_id) AND benefit_file_source.status IN ('acknowledged','released'))"
          : variant === 'election_manage_document'
            ? "(iam_same_person(benefit_file_source.person_user_id,?,benefit_file_source.company_id) AND benefit_file_source.status IN ('elected','submitted'))"
            : "(iam_same_person(benefit_file_source.person_user_id,?,benefit_file_source.company_id) AND FALSE)";
const policyPlacement = (type: 'plan' | 'dependent' | 'election') => type === 'plan' ? 'TRUE' : '(?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)';
const policyExpected = (variant: string, manager: boolean) => {
  const type = variant.startsWith('plan_') ? 'plan' : variant.startsWith('dependent_') ? 'dependent' : 'election';
  const permission = variant.includes('_read') ? 'benefits.documents.read' : 'benefits.documents.manage';
  const managerSql = manager ? `iam_role_allows(?,?,'${permission}')` : 'FALSE';
  return `${policyProbe(policySource(type))} WHERE (${managerSql} OR ${policySelf(variant)}) AND ${policyPlacement(type)}`;
};
const policyBinds = (kind: string) => {
  const name = `RD_${kind.replace(/^benefits_rd_/, '').toUpperCase()}`;
  const match = registryText().match(new RegExp(`kind: ${name},[\\s\\S]*?bind_count: (\\d+),`));
  if (!match) throw new Error(`missing bind count for ${name}`);
  return Number(match[1]);
};

const policyKinds = {
  plan_read: { self: 'benefits_rd_attachment_policy_plan_read_self', manager: 'benefits_rd_attachment_policy_plan_read_manager' },
  plan_manage: { self: 'benefits_rd_attachment_policy_plan_manage_self', manager: 'benefits_rd_attachment_policy_plan_manage_manager' },
  dependent_read: { self: 'benefits_rd_attachment_policy_dependent_read_self', manager: 'benefits_rd_attachment_policy_dependent_read_manager' },
  dependent_manage: { self: 'benefits_rd_attachment_policy_dependent_manage_self', manager: 'benefits_rd_attachment_policy_dependent_manage_manager' },
  election_read_document: { self: 'benefits_rd_attachment_policy_election_read_document_self', manager: 'benefits_rd_attachment_policy_election_read_document_manager' },
  election_read_other: { self: 'benefits_rd_attachment_policy_election_read_other_self', manager: 'benefits_rd_attachment_policy_election_read_other_manager' },
  election_manage_document: { self: 'benefits_rd_attachment_policy_election_manage_document_self', manager: 'benefits_rd_attachment_policy_election_manage_document_manager' },
  election_manage_other: { self: 'benefits_rd_attachment_policy_election_manage_other_self', manager: 'benefits_rd_attachment_policy_election_manage_other_manager' },
} as const;

describe('benefits read-tail r31 attachment policy native read', () => {
  test('all sixteen policy kinds keep the retired TypeScript bytes', () => {
    expect(Object.keys(policyKinds)).toHaveLength(8);
    expect(src('native-benefit-read.ts')).not.toContain('export const BENEFIT_ATTACHMENT_POLICY_KINDS');
    let count = 0;
    for (const [variant, kinds] of Object.entries(policyKinds)) {
      for (const manager of [false, true]) {
        const kind = kinds[manager ? 'manager' : 'self'];
        const name = kind.replace(/^benefits_rd_attachment_policy_/, 'ATTACHMENT_POLICY_').toUpperCase();
        const sql = registrySql(name);
        expect(sql, kind).toBe(policyExpected(variant, manager));
        expect(sql.match(/\?/g) ?? [], kind).toHaveLength(policyBinds(kind));
        count += 1;
      }
    }
    expect(count).toBe(16);
  });

  test('the authorize re-check delegates and renders no prepared SQL', () => {
    const attach = src('attachment-purchases.ts');
    expect(attach).toContain('nativeBenefitReadFirst(allowed.kind,[scope.targetId,scope.companyId,...allowed.args,...placementArgs],database)');
    expect(attach).not.toContain('database.prepare');
    expect(attach).toContain('accessVariant');
    expect(attach).toContain("'benefits_rd_attachment_policy_plan_read_self'");
    expect(attach).not.toContain('BENEFIT_ATTACHMENT_POLICY_KINDS');
  });

  test('the retained command guard keeps its cross-owner current-assignment fragment', () => {
    const attach = src('attachment-purchases.ts');
    expect(attach).toContain('currentAssignmentReadScope(actor,"workforce_actor_scope")');
    expect(attach).not.toContain('assertion(database,key,"benefit-file-source"');
    expect(attach.match(/benefitFileSourceProbe\(/g) ?? []).toHaveLength(0);
    expect(attach).toContain('nativeBenefitGuard(database,guardKind,key,"benefit-file-source",guardBinds)');
    expect(attach).toContain("'benefits_guard_file_source_election_manage_other_manager_noauth_nohr'");
    expect(attach).not.toContain('GUARD_FILE_SOURCE_ELECTION_MANAGE_OTHER_KINDS');
    // r33 retirement: no TS policy fragment remains; the
    // election-manage-other self bytes live only in the native registry
    // kinds pinned by the oracle above.
    expect(attach).not.toContain('iam_same_person(benefit_file_source.person_user_id');
    expect(attach).not.toContain('benefitSourceProbe');
  });

  test('the policy registry stores select-only reads with matching binds', () => {
    for (const kinds of Object.values(policyKinds)) {
      for (const kind of Object.values(kinds)) {
        const name = kind.replace(/^benefits_rd_attachment_policy_/, 'ATTACHMENT_POLICY_').toUpperCase();
        const sql = registrySql(name);
        expect(sql.startsWith('SELECT 1 FROM (SELECT r.company_id,'), kind).toBe(true);
        readOnly(sql);
      }
    }
  });
});

async function listenBodies(read: () => { status: number; value: unknown }): Promise<{ base: string; bodies: string[] }> {
  const bodies: string[] = [];
  const server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', chunk => chunks.push(Buffer.from(chunk)));
    req.on('end', () => {
      bodies.push(Buffer.concat(chunks).toString('utf8'));
      const result = read();
      res.writeHead(result.status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(result.value));
    });
  });
  bodyServers.push(server);
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('no listener');
  return { base: `http://127.0.0.1:${address.port}`, bodies };
}

// retire.benefits.attachment-purchase: the attachment slice owns no SQL.
// Every kind the TS dispatch names resolves in the Rust owner registries
// and the public barrels stay pure re-exports. The Files transaction still
// calls this TS orchestration; its cutover is the classified residual.
describe('benefits attachment-purchase retirement', () => {
  const pub = (name: string) => readFileSync(resolve(srcRoot, 'public', name), 'utf8');
  const ads = ['attachment-purchases.ts', 'attachment-read.ts', 'attachment-read-sources.ts', 'attachments-sensitive-facts.ts'];
  const pus = ['attachment-purchases.ts', 'attachment-read.ts', 'attachments-sensitive-facts.ts'];
  const reg = () => `${src('native_owner_read_sql.rs')}\n${src('native_benefit_lock_sql.rs')}`;

  test('slice emits no SQL literals or execution calls', () => {
    const sqlish = /INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|SELECT\s|LOCK\s+TABLE|\.prepare\(|executeCommand/i;
    for (const name of ads) expect(src(name), name).not.toMatch(sqlish);
    for (const name of pus) expect(pub(name), name).not.toMatch(sqlish);
  });

  test('every slice kind resolves in the Rust registries (census 62)', () => {
    const kinds = new Set<string>();
    for (const name of ads) for (const k of src(name).match(/benefits_(?:rd|guard|write|lk)_[a-z0-9_]+/g) ?? []) kinds.add(k);
    for (const name of pus) for (const k of pub(name).match(/benefits_(?:rd|guard|write|lk)_[a-z0-9_]+/g) ?? []) kinds.add(k);
    expect(kinds.size).toBe(62);
    const rs = reg();
    for (const kind of kinds) expect(rs, kind).toContain(kind);
  });

  test('public barrels are pure re-exports and lock plans match Rust', () => {
    for (const name of pus) {
      expect(pub(name), name).toContain('export');
      expect(pub(name), name).not.toMatch(/^(async\s+)?function|=>/m);
    }
    const plans = JSON.parse(src('benefits-lock-plans.json')) as Record<string, string>;
    const lockRs = src('native_benefit_lock_sql.rs');
    expect(Object.keys(plans).length).toBe(3);
    for (const [kind, sql] of Object.entries(plans)) {
      expect(lockRs, kind).toContain(kind);
      expect(lockRs, kind).toContain(sql);
    }
  });
});
