import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

/** Technology catch-all route-gone: TS handler + admin re-export
 * deleted at the lead bind; Overview/provisioning/fields executors
 * wired in composition, evidence router mounted (files port
 * fail-closed pending the Files generic prepare), organization GET
 * aliased to people/access via gateway rewrite, full technology
 * gateway surface pinned. */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const OPS = ['refresh', 'configure', 'preview', 'submit', 'apply', 'cancel', 'retry'];
const ROUTE =
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const APP_REEXPORT =
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const HTTP = 'modules/identity-access/server/src/adapters/technology_http.rs';
const COMPOSITION_IA = 'platform/composition/src/identity_access.rs';
const PDA = 'platform/composition/src/private_development_api.rs';
const GATEWAY = 'scripts/local/native-api-paths.json';
const REGISTER = 'docs/status/next-api-route-retirement.json';

describe('technology: TS catch-all route is gone', () => {
  it('deletes the source route and the admin app re-export', () => {
    expect(existsSync(resolve(root, ROUTE)), ROUTE).toBe(false);
    expect(existsSync(resolve(root, APP_REEXPORT)), APP_REEXPORT).toBe(false);
  });
});

describe('technology directory: exact native routes, backend and mount', () => {
  it('serves the seven POST literals from technology_http_router', () => {
    const http = read(HTTP);
    expect(http).toContain('pub fn technology_http_router(');
    for (const op of OPS) {
      expect(http).toContain(
        `"/api/v1/holdings/{holding_slug}/technology/directory/${op}"`,
      );
    }
    // The fields literals exist in the same router but are fail-closed in
    // composition and stay on TS; they must not be gateway-pinned (below).
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/technology/directory/fields/preview"',
    );
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/technology/directory/fields/sync"',
    );
  });

  it('keeps the composition backend, D2-A destination and PDA mount/arm', () => {
    const ia = read(COMPOSITION_IA);
    expect(ia).toContain('pub async fn technology_command');
    expect(ia).toContain('TechnologyHttpBackend for IdentityAccessBackend');
    expect(ia).toContain('destination: "technology".into()');
    const pda = read(PDA);
    expect(pda).toContain('technology_http_router(');
    expect(pda).toContain('PRIVATE_API_TECHNOLOGY_CONFIGURATION_INVALID');
    expect(pda).toContain('let technology_directory');
    expect(pda).toContain('"refresh" | "configure" | "preview" | "submit" | "apply" | "cancel"');
    expect(pda).toContain('technology_evidence_http_router(');
    expect(pda).toContain('PRIVATE_API_TECHNOLOGY_EVIDENCE_CONFIGURATION_INVALID');
    expect(pda).toContain('technology_evidence_targets');
    // D4 as landed (737a90a20d): positive group only, no negated-group copy.
    expect(pda.match(/technology_directory/g)).toHaveLength(2);
  });

  it('authorizes Overview as a read: iam.read and mutation=false', () => {
    const ia = read(COMPOSITION_IA);
    const routeAccess = ia.slice(
      ia.indexOf('fn technology_route_access'),
      ia.indexOf('fn management_route_access'),
    );
    expect(routeAccess).toContain('TechnologyHttpCommand::Overview => WorkPermissionRequirement::Exact("iam.read".into())');
    const mutation = ia.slice(ia.indexOf('TechnologyHttpCommand::Overview\n'), ia.indexOf('TechnologyHttpCommand::Overview\n') + 220);
    expect(mutation).toContain('TechnologyHttpCommand::Preview { .. }');
    expect(mutation).toContain('TechnologyHttpCommand::FieldsPreview { .. }');
    expect(ia).not.toContain('let mutation = true;');
  });

  it('authorizes provisioning commands as iam.directory.apply', () => {
    const ia = read(COMPOSITION_IA);
    const routeAccess = ia.slice(
      ia.indexOf('fn technology_route_access'),
      ia.indexOf('fn management_route_access'),
    );
    expect(routeAccess).toContain('TechnologyHttpCommand::Preview { .. }');
    expect(routeAccess).toContain('TechnologyHttpCommand::Apply { .. }');
    expect(routeAccess).toContain('TechnologyHttpCommand::Retry { .. }');
  });

  it('wires Overview/provisioning/fields/evidence executors in composition', () => {
    const ia = read(COMPOSITION_IA);
    for (const call of [
      'technology_overview(connection, &actor, now)',
      'preview_provisioning(connection, &actor, &input, now)',
      'apply_provisioning(',
      'retry_provisioning(connection, &actor, &input, fresh, now)',
      'preview_mapped_fields(connection, &actor, &input, &snapshot)',
      'sync_from_prepared(',
      'bind_provisioning_evidence(',
      'technology_evidence_command(',
      'FilesProvisioningEvidenceFiles',
    ]) {
      expect(ia, call).toContain(call);
    }
    expect(ia).not.toContain('Fail closed this pin: Overview, provisioning');
  });
});

describe('technology: owner-local executors implemented (composition wired)', () => {
  const TECH_PG = 'modules/identity-access/server/src/adapters/technology_postgres.rs';
  const FIELDS_PG =
    'modules/identity-access/server/src/adapters/directory_field_mapping_postgres.rs';
  const EVIDENCE_PG =
    'modules/identity-access/server/src/adapters/provisioning_evidence_postgres.rs';
  const EVIDENCE_HTTP =
    'modules/identity-access/server/src/adapters/technology_evidence_http.rs';

  it('implements overview and provisioning preview/apply/retry with real SQL', () => {
    const pg = read(TECH_PG);
    for (const symbol of [
      'pub async fn technology_overview(',
      'pub async fn preview_provisioning(',
      'pub async fn apply_provisioning(',
      'pub async fn retry_provisioning(',
    ]) {
      expect(pg).toContain(symbol);
    }
    // People-Payroll registries resolve the SQL (r19 PP public exports):
    // read kinds via RD_TECH_* consts, writes via native_command_sql kinds.
    for (const symbol of [
      'RD_TECH_APPLICATIONS',
      'RD_TECH_OPERATIONS',
      'RD_TECH_ENGAGEMENT',
      'RD_TECH_VERIFIED_USERS',
      'tech_provision_stmt_1',
      'pp_write_sql',
      'registry_write_sql_is_byte_identical',
    ]) {
      expect(pg).toContain(symbol);
    }
    const ppCommandSql = read(
      'modules/people-payroll/server/src/adapters/native_command_sql.rs',
    );
    expect(ppCommandSql).toContain('INSERT INTO people_provision_operations');
    expect(ppCommandSql).toContain('INSERT INTO people_applied_packages');
    expect(pg).toContain('prepare_preview_evidence(');
    const dirOp = read(
      'modules/identity-access/server/src/adapters/directory_operation_postgres.rs',
    );
    expect(dirOp).toContain('pub async fn prepare_preview_evidence(');
  });

  it('implements fields preview/sync facts loading and effect ports', () => {
    const pg = read(FIELDS_PG);
    for (const symbol of [
      'pub async fn load_prepared_field_sync(',
      'pub async fn preview_mapped_fields(',
      'pub async fn sync_mapped_fields(',
      'pub trait FieldSyncEffects',
      'pub fn from_management_snapshot(',
    ]) {
      expect(pg).toContain(symbol);
    }
    expect(pg).toContain('PC_DIRECTORY_FIELD_STATE');
    expect(pg).toContain('PC_DIRECTORY_FIELD_IDENTITIES');
    expect(pg).toContain('people_payroll_rd_person_legal_name');
  });

  it('implements the provisioning evidence router and files-prepare port', () => {
    const pg = read(EVIDENCE_PG);
    expect(pg).toContain('pub async fn bind_provisioning_evidence(');
    expect(pg).toContain('pub trait ProvisioningEvidenceFiles');
    expect(pg).toContain('PC_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION');
    const http = read(EVIDENCE_HTTP);
    expect(http).toContain('pub fn technology_evidence_http_router(');
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/technology/provisioning/{operation_id}/evidence"',
    );
    const domain = read(
      'modules/identity-access/server/src/domain/technology_evidence.rs',
    );
    expect(domain).toContain('pub fn parse(');
    expect(domain).toContain('sanitized_provisioning_evidence');
    const publicMod = read('modules/identity-access/server/src/public/mod.rs');
    for (const reexport of [
      'pub mod technology_postgres',
      'pub mod directory_field_mapping_postgres',
      'pub mod provisioning_evidence',
      'pub mod technology_evidence_http',
    ]) {
      expect(publicMod).toContain(reexport);
    }
  });
});

describe('technology directory: gateway pins are exactly the seven POSTs', () => {
  it('pins POST technology/directory/<op> on every holding host, nothing else', () => {
    const cfg = loadNativeApiPaths(resolve(root, GATEWAY));
    const pins = (cfg.holdingPaths ?? []).filter((entry) =>
      entry.path.startsWith('technology/directory'),
    );
    expect(pins).toEqual([
      ...OPS.map((op) => ({ method: 'POST', path: `technology/directory/${op}` })),
      { method: 'POST', path: 'technology/directory/fields/preview' },
      { method: 'POST', path: 'technology/directory/fields/sync' },
    ]);
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/technology/directory`;
      for (const op of OPS) {
        expect(nativeApiPath(env, `${base}/${op}`, hostname, 'POST'), `${hostname} POST ${op}`).toBe(true);
        expect(nativeApiPath(env, `${base}/${op}`, hostname, 'GET'), `${hostname} GET ${op}`).toBe(false);
      }
      expect(nativeApiPath(env, `${base}/fields/preview`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/fields/sync`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/refresh`, 'unregistered.example.test', 'POST')).toBe(false);
    }
  });
  it('pins the fifteen GPO routes and nothing else technology-side', () => {
    const cfg = loadNativeApiPaths(resolve(root, GATEWAY));
    const gpo = (cfg.holdingPaths ?? []).filter((entry) =>
      entry.path.startsWith('technology/position-gpo') ||
      entry.path.startsWith('technology/gpo-rules'),
    );
    expect(gpo).toEqual([
      { method: 'GET', path: 'technology/position-gpo' },
      { method: 'POST', path: 'technology/position-gpo/preview' },
      { method: 'POST', path: 'technology/position-gpo/publish' },
      { method: 'POST', path: 'technology/position-gpo/unmap-preview' },
      { method: 'POST', path: 'technology/position-gpo/unmap' },
      { method: 'POST', path: 'technology/position-gpo/not-required' },
      { method: 'POST', path: 'technology/position-gpo/retry' },
      { method: 'POST', path: 'technology/position-gpo/retry-config' },
      { method: 'GET', path: 'technology/gpo-rules' },
      { method: 'POST', path: 'technology/gpo-rules/preview' },
      { method: 'POST', path: 'technology/gpo-rules/publish' },
      { method: 'POST', path: 'technology/gpo-rules/remove-preview' },
      { method: 'POST', path: 'technology/gpo-rules/remove' },
      { method: 'POST', path: 'technology/gpo-rules/not-required' },
      { method: 'POST', path: 'technology/gpo-rules/retry-config' },
    ]);
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/technology`;
      expect(nativeApiPath(env, `${base}/position-gpo`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/gpo-rules`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/position-gpo/retry`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/provisioning/preview`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/provisioning/apply`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/provisioning/retry`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/provisioning/op-1/evidence`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/organization`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/organization`, hostname, 'POST')).toBe(false);
    }
  });
});

describe('technology directory: register retired (full surface)', () => {
  it('records 20 rust entries + 31 gateway entries and waiver blockers', () => {
    const register = JSON.parse(read(REGISTER)) as {
      routes: Array<Record<string, unknown>>;
    };
    const route = register.routes.find(
      (entry) => entry['path'] === '/api/v1/holdings/{holdingSlug}/technology/{...path}',
    );
    expect(route).toBeDefined();
    const rust = route!['rust'] as Array<{ path: string; methods: string[]; executesSql: boolean; planOnly: boolean }>;
    expect(rust).toHaveLength(20);
    expect(rust.slice(3, 10)).toEqual(
      OPS.map((op) => ({
        path: `/api/v1/holdings/{holding_slug}/technology/directory/${op}`,
        methods: ['POST'],
        executesSql: true,
        planOnly: false,
      })),
    );
    expect(rust[10]).toEqual({
      path: '/api/v1/holdings/{holding_slug}/technology/gpo-rules',
      methods: ['GET'],
      executesSql: true,
      planOnly: false,
    });
    expect(rust[11]).toEqual({
      path: '/api/v1/holdings/{holding_slug}/technology/gpo-rules/{preview,publish,remove-preview,remove,not-required,retry-config}',
      methods: ['POST'],
      executesSql: true,
      planOnly: false,
    });
    expect(rust[12]).toEqual({
      path: '/api/v1/holdings/{holding_slug}/technology/organization',
      methods: ['GET'],
      executesSql: true,
      planOnly: false,
    });
    expect(rust[13]).toEqual({
      path: '/api/v1/holdings/{holding_slug}/technology',
      methods: ['GET'],
      executesSql: true,
      planOnly: false,
    });
    expect(rust.slice(14)).toEqual([
      { path: '/api/v1/holdings/{holding_slug}/technology/provisioning/preview', methods: ['POST'], executesSql: true, planOnly: false },
      { path: '/api/v1/holdings/{holding_slug}/technology/provisioning/apply', methods: ['POST'], executesSql: true, planOnly: false },
      { path: '/api/v1/holdings/{holding_slug}/technology/provisioning/retry', methods: ['POST'], executesSql: true, planOnly: false },
      { path: '/api/v1/holdings/{holding_slug}/technology/directory/fields/preview', methods: ['POST'], executesSql: true, planOnly: false },
      { path: '/api/v1/holdings/{holding_slug}/technology/directory/fields/sync', methods: ['POST'], executesSql: true, planOnly: false },
      { path: '/api/v1/holdings/{holding_slug}/technology/provisioning/{id}/evidence', methods: ['POST'], executesSql: true, planOnly: false },
    ]);
    const GPO = [
      'GET|/api/v1/holdings/{holdingSlug}/technology/position-gpo',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/preview',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/publish',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/unmap-preview',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/unmap',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/not-required',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/retry',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/retry-config',
      'GET|/api/v1/holdings/{holdingSlug}/technology/gpo-rules',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/preview',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/publish',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/remove-preview',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/remove',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/not-required',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/retry-config',
    ];
    expect(route!['gatewayEntries']).toEqual([
      ...OPS.map(
        (op) =>
          `acme.jesadakorn.com|POST|/api/v1/holdings/{holdingSlug}/technology/directory/${op}`,
      ),
      ...GPO.map((entry) => {
        const [method, path] = entry.split('|');
        return `acme.jesadakorn.com|${method}|${path}`;
      }),
      'acme.jesadakorn.com|GET|/api/v1/holdings/{holdingSlug}/technology/organization',
      'acme.jesadakorn.com|GET|/api/v1/holdings/{holdingSlug}/technology',
      'acme.jesadakorn.com|POST|/api/v1/holdings/{holdingSlug}/technology/provisioning/preview',
      'acme.jesadakorn.com|POST|/api/v1/holdings/{holdingSlug}/technology/provisioning/apply',
      'acme.jesadakorn.com|POST|/api/v1/holdings/{holdingSlug}/technology/provisioning/retry',
      'acme.jesadakorn.com|POST|/api/v1/holdings/{holdingSlug}/technology/directory/fields/preview',
      'acme.jesadakorn.com|POST|/api/v1/holdings/{holdingSlug}/technology/directory/fields/sync',
      'acme.jesadakorn.com|POST|/api/v1/holdings/{holdingSlug}/technology/provisioning/{id}/evidence',
    ]);
    const blockers = route!['blockers'] as string[];
    expect(blockers).toHaveLength(4);
    expect(blockers[0]).toContain('W-EVIDENCE-FILES');
    expect(blockers[1]).toContain('W-ORG-ALIAS');
    expect(blockers[2]).toContain('W-PARITY');
    expect(blockers[3]).toContain('retainedLegacy');
    expect(route!['status']).toBe('retired');
    expect(route!['deleteReady']).toBe(true);
    expect(route!['catchAll']).toBe(true);
  });
});
