import { describe, expect, test, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));

import { nativeBenefitReadPlan } from '../../../modules/benefits/server/src/adapters/native-benefit-read';

const adapters = resolve(__dirname, '../../../modules/benefits/server/src/adapters');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

const publishedPlansEngKinds = [
  'benefits_rd_exec_metric_published_plans_eng_perm_noauth_nohr',
  'benefits_rd_exec_metric_published_plans_eng_perm_noauth_hr',
  'benefits_rd_exec_metric_published_plans_eng_perm_auth_nohr',
  'benefits_rd_exec_metric_published_plans_eng_perm_auth_hr',
  'benefits_rd_exec_metric_published_plans_eng_noperm_noauth_nohr',
  'benefits_rd_exec_metric_published_plans_eng_noperm_noauth_hr',
  'benefits_rd_exec_metric_published_plans_eng_noperm_auth_nohr',
  'benefits_rd_exec_metric_published_plans_eng_noperm_auth_hr',
] as const;
const activeElectionsEngKinds = [
  'benefits_rd_exec_metric_active_elections_eng_perm_noauth_nohr',
  'benefits_rd_exec_metric_active_elections_eng_perm_noauth_hr',
  'benefits_rd_exec_metric_active_elections_eng_perm_auth_nohr',
  'benefits_rd_exec_metric_active_elections_eng_perm_auth_hr',
  'benefits_rd_exec_metric_active_elections_eng_noperm_noauth_nohr',
  'benefits_rd_exec_metric_active_elections_eng_noperm_noauth_hr',
  'benefits_rd_exec_metric_active_elections_eng_noperm_auth_nohr',
  'benefits_rd_exec_metric_active_elections_eng_noperm_auth_hr',
] as const;
const activeElectionsSourceEngKinds = [
  'benefits_rd_exec_metric_active_elections_source_eng_perm_auth_hr_rev',
  'benefits_rd_exec_metric_active_elections_source_eng_perm_auth_hr_norev',
  'benefits_rd_exec_metric_active_elections_source_eng_noperm_auth_hr_rev',
  'benefits_rd_exec_metric_active_elections_source_eng_noperm_auth_hr_norev',
  'benefits_rd_exec_metric_active_elections_source_eng_perm_noauth_nohr_rev',
  'benefits_rd_exec_metric_active_elections_source_eng_perm_noauth_hr_rev',
  'benefits_rd_exec_metric_active_elections_source_eng_perm_auth_nohr_rev',
  'benefits_rd_exec_metric_active_elections_source_eng_perm_noauth_nohr_norev',
  'benefits_rd_exec_metric_active_elections_source_eng_perm_noauth_hr_norev',
  'benefits_rd_exec_metric_active_elections_source_eng_perm_auth_nohr_norev',
  'benefits_rd_exec_metric_active_elections_source_eng_noperm_noauth_nohr_rev',
  'benefits_rd_exec_metric_active_elections_source_eng_noperm_noauth_hr_rev',
  'benefits_rd_exec_metric_active_elections_source_eng_noperm_auth_nohr_rev',
  'benefits_rd_exec_metric_active_elections_source_eng_noperm_noauth_nohr_norev',
  'benefits_rd_exec_metric_active_elections_source_eng_noperm_noauth_hr_norev',
  'benefits_rd_exec_metric_active_elections_source_eng_noperm_auth_nohr_norev',
] as const;
const activeElectionsSourceEnforcedKinds = [
  'benefits_rd_exec_metric_active_elections_source_enforced_perm_noauth_nohr_norev',
  'benefits_rd_exec_metric_active_elections_source_enforced_perm_noauth_nohr_rev',
  'benefits_rd_exec_metric_active_elections_source_enforced_perm_noauth_hr_norev',
  'benefits_rd_exec_metric_active_elections_source_enforced_perm_noauth_hr_rev',
  'benefits_rd_exec_metric_active_elections_source_enforced_perm_auth_nohr_norev',
  'benefits_rd_exec_metric_active_elections_source_enforced_perm_auth_nohr_rev',
  'benefits_rd_exec_metric_active_elections_source_enforced_noperm_noauth_nohr_norev',
  'benefits_rd_exec_metric_active_elections_source_enforced_noperm_noauth_nohr_rev',
  'benefits_rd_exec_metric_active_elections_source_enforced_noperm_noauth_hr_norev',
  'benefits_rd_exec_metric_active_elections_source_enforced_noperm_noauth_hr_rev',
  'benefits_rd_exec_metric_active_elections_source_enforced_noperm_auth_nohr_norev',
  'benefits_rd_exec_metric_active_elections_source_enforced_noperm_auth_nohr_rev',
  'benefits_rd_exec_metric_active_elections_source_enforced_perm_auth_hr_rev',
  'benefits_rd_exec_metric_active_elections_source_enforced_perm_auth_hr_norev',
  'benefits_rd_exec_metric_active_elections_source_enforced_noperm_auth_hr_rev',
  'benefits_rd_exec_metric_active_elections_source_enforced_noperm_auth_hr_norev',
] as const;

describe('retire.benefits.exec-metric-engineering-fallback closure', () => {
  test('projection has no TS SQL fallback and fails closed via ENG templates', () => {
    const text = src('executive-metric-projections.ts');
    expect(text).not.toMatch(/\bSELECT\b/);
    expect(text).not.toContain('benefitMetricCountSql');
    expect(text).not.toContain('retained TypeScript builder');
    expect(text).toContain('execEngKind');
    expect(text).toContain('activeSourceEngKind');
    expect(text).not.toContain('validateEngScheduled');
    expect(text).toContain('"BENEFIT_OWNER_READ_UNAVAILABLE"');
    expect(text).toContain("'workforce_actor_scope.company_id'");
    expect(text).toContain("'benefit_source.company_id'");
  });

  test('ENG kind maps are complete (8+8 main, 16 source) and mirrored in Rust', () => {
    const projection = src('executive-metric-projections.ts');
    const bridge = src('native-benefit-read.ts');
    for (const kind of [
      ...publishedPlansEngKinds,
      ...activeElectionsEngKinds,
      ...activeElectionsSourceEngKinds,
      ...activeElectionsSourceEnforcedKinds,
    ]) {
      expect(projection, kind).toContain(kind);
    }
    for (const name of [
      'RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN',
      'RD_EXEC_METRIC_PUBLISHED_PLANS_ENFORCED_KINDS',
      'RD_EXEC_METRIC_ACTIVE_ELECTIONS_OPEN',
      'RD_EXEC_METRIC_ACTIVE_ELECTIONS_ENFORCED_KINDS',
      'RD_EXEC_METRIC_ACTIVE_ELECTIONS_SOURCE_ENFORCED_KINDS',
      'RD_EXEC_METRIC_PUBLISHED_PLANS_ENG_KINDS',
      'RD_EXEC_METRIC_ACTIVE_ELECTIONS_ENG_KINDS',
      'RD_EXEC_METRIC_ACTIVE_ELECTIONS_SOURCE_ENG_KINDS',
    ]) {
      expect(projection, name).not.toContain(name);
      expect(bridge, name).not.toContain(`export const ${name}`);
    }
    const rust = src('native_owner_read_sql.rs');
    for (const kind of [
      ...publishedPlansEngKinds,
      ...activeElectionsEngKinds,
      ...activeElectionsSourceEngKinds,
    ]) {
      expect(rust, kind).toContain(kind);
    }
    expect(rust).toContain('ENG_STATEMENTS.len(), 96');
  });

  test('all 66 TS exec kinds are Rust-registered and command-plan is composition-mounted', () => {
    const projection = src('executive-metric-projections.ts');
    const rust = src('native_owner_read_sql.rs');
    const kinds = [...new Set(projection.match(/benefits_rd_exec_metric_[a-z0-9_]+/g) ?? [])];
    expect(kinds.length).toBe(66);
    for (const kind of kinds) {
      expect(rust, kind).toContain(kind);
    }
    expect(rust.match(/NativeBenefitEngStatement \{ statement:/g)?.length).toBe(96);
    // Owner execution proof (read-only citations): the command-plan route
    // resolves ENG kinds through plan_eng_statement under the 72-bind cap,
    // and composition merges the benefits command router for each Holding.
    const http = src('command_http.rs');
    expect(http).toContain('/api/v1/holdings/{holding_slug}/benefits/command-plan');
    expect(http).toContain('is_eng(kind)');
    expect(http).toContain('plan_eng_statement(kind, values.clone())');
    expect(http).toContain('values.len() > 72');
    const composition = readFileSync(
      resolve(__dirname, '../../../platform/composition/src/private_development_api.rs'),
      'utf8',
    );
    expect(composition).toContain('BenefitsCommandHttpTarget');
    expect(composition).toContain('benefits_command_http_router(');
    // The validator mirror is retired; the bridge carries no SQL text.
    const bridge = src('native-benefit-read.ts');
    expect(bridge).not.toMatch(/\bSELECT\b/);
    expect(bridge).not.toContain('validateEngScheduled');
  });

  test('ENG scheduled validation lives only in the Rust planner', () => {
    const bridge = src('native-benefit-read.ts');
    expect(bridge).not.toContain('validateEngScheduled');
    expect(bridge).not.toContain('validateRosterIdentity');
    const rust = src('native_owner_read_sql.rs');
    expect(rust).toContain('fn validate_eng_scheduled(');
    expect(rust).toContain('fn validate_roster_identity(');
    expect(rust).toContain('pub fn plan_eng_statement(');
  });

  test('72-bind cap admits 69-bind auth+hr ENG drilldown and rejects 73', async () => {
    // The owner-read client factory is module-private (lane 208); the cap is
    // exercised through the live nativeBenefitReadPlan entry point against a
    // loopback owner listener that echoes binds back as the planned reply.
    let server: Server | undefined;
    const original = process.env.ERPX_NATIVE_BENEFITS_OWNER_READ_CONFIG;
    try {
      server = createServer((req, res) => {
        const chunks: Buffer[] = [];
        req.on('data', chunk => chunks.push(Buffer.from(chunk)));
        req.on('end', () => {
          const { values } = JSON.parse(Buffer.concat(chunks).toString('utf8')) as { values: unknown[] };
          res.writeHead(200, { 'content-type': 'application/json' });
          res.end(JSON.stringify({ data: { statements: [{ sql: 'SELECT 1', values }] } }));
        });
      });
      await new Promise<void>(resolveListen => server!.listen(0, '127.0.0.1', resolveListen));
      const address = server.address();
      if (!address || typeof address === 'string') throw new Error('no listener');
      process.env.ERPX_NATIVE_BENEFITS_OWNER_READ_CONFIG = JSON.stringify({
        privateBaseUrl: `http://127.0.0.1:${address.port}`,
        host: 'example.test',
        holdingSlug: 'acme',
        origin: 'https://example.test',
        timeoutMs: 1000,
      });
      const engKind = 'benefits_rd_exec_metric_active_elections_source_eng_perm_auth_hr_rev';
      const binds69 = [...Array.from({ length: 67 }, () => 'x'), 'FALSE', 'FALSE'];
      await expect(nativeBenefitReadPlan(engKind, binds69)).resolves.toEqual({ sql: 'SELECT 1', values: binds69 });
      await expect(nativeBenefitReadPlan(engKind, [...binds69, 'x', 'x', 'x', 'x'])).rejects.toMatchObject({ status: 503 });
      const client = src('native-benefit-read.ts');
      expect(client).not.toContain('export function createBenefitOwnerReadClient');
      expect(client).not.toContain('export function benefitOwnerReadConfiguration');
      expect(client).not.toContain('export function readBenefitReadReply');
      expect(client).not.toContain('export const NATIVE_BENEFITS_OWNER_READ_CONFIG');
    } finally {
      if (original === undefined) delete process.env.ERPX_NATIVE_BENEFITS_OWNER_READ_CONFIG;
      else process.env.ERPX_NATIVE_BENEFITS_OWNER_READ_CONFIG = original;
      if (server) {
        server.closeAllConnections?.();
        await new Promise<void>(resolveClose => server!.close(() => resolveClose()));
      }
    }
  });
});
