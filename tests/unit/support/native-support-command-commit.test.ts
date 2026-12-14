import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, it, expect } from 'vitest';

const src = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8');

const runtime = src('../../../modules/support/server/src/adapters/command-runtime.ts');
const commit = src('../../../modules/support/server/src/adapters/native-support-command.ts');
const route = src('../../../modules/support/server/src/adapters/native_command_http.rs');
const ledger = src('../../../modules/support/server/src/adapters/native_command_pg.rs');
const mount = src('../../../platform/composition/src/native_lane_mounts.rs');
const readBridge = src('../../../modules/support/server/src/adapters/native-support-read.ts');
const metricsBridge = src('../../../platform/runtime/server/src/adapters/executive/metrics.ts');
const serviceAccess = src('../../../modules/support/server/src/adapters/service-access.ts');
const portalSources = src('../../../modules/support/server/src/adapters/ticket-portal-sources.ts');
const appCommand = src('../../../modules/support/server/src/application/command.ts');
const appServiceAccess = src('../../../modules/support/server/src/application/service-access.ts');
const purchaseBoundary = src('../../../modules/commercial/server/src/adapters/purchase-command-boundary.ts');

const index = (source: string, pattern: RegExp): number => {
  const at = source.search(pattern);
  if (at < 0) throw new Error(`missing ${pattern}`);
  return at;
};

describe('native Support workflow receipt ledger', () => {
  it('removes the reachable TypeScript executeCommand writer', () => {
    expect(runtime).not.toMatch(/executeCommand/);
    expect(runtime).toMatch(/import \{ replayCommand \} from "@erpx\/workflow-server\/public\/commands"/);
    expect(runtime).toMatch(/nativeSupportCommandCommit\(write, command\.actor, command\.key, command\.operation, command\.input/);
    expect(runtime).toMatch(/purchaseCommandBoundary\(write, mode, command\.key, scope\)/);
    expect(runtime).toMatch(/checkPurchasedCapability\(write, mode, \{ \.\.\.scope, purpose: "history" \}\)/);
    expect(runtime).toMatch(/purchaseCommandFailure\(error\) \?\? error/);
    expect(runtime).toMatch(/replayCommand\(write, a, key, operation, id, input\)/);
  });

  it('keeps replay and every caller guard ahead of the native ledger write', () => {
    expect(commit).not.toMatch(/\bexecuteCommand\s*\(/);
    expect(commit).toMatch(/replayCommand<Result>\(db, actor, key, operation, recordId, input\)/);
    for (const field of [
      'actor: actor.userId',
      'assignment: actor.assignmentId',
      'role: actor.role',
      'authority: actor.authority',
      'company: actor.companyId',
      'operation,',
      'recordId,',
      'input,',
    ]) expect(commit).toContain(field);

    const guards = index(commit, /workContextGuards\(db, actor, key\)/);
    const iam = index(commit, /iamMutationGuards\(db, actor, key\)/);
    const assignment = index(commit, /workflowAssignmentGuard\(db, actor, key\)/);
    const effects = index(commit, /\.\.\.effects/);
    const boundary = index(commit, /\.\.\.\(boundary\?\.after \?\? \[\]\)/);
    const receipt = index(commit, /supportNativeCommandReceipt\(actor, key, now, \{/);
    const clear = index(commit, /clearWorkflowCommandAssertions\(db, key\)\.run\(\)/);
    expect(guards).toBeLessThan(iam);
    expect(iam).toBeLessThan(assignment);
    expect(assignment).toBeLessThan(effects);
    expect(effects).toBeLessThan(boundary);
    expect(boundary).toBeLessThan(receipt);
    expect(receipt).toBeLessThan(clear);
    expect(commit).toMatch(/boundary\?\.observe\?\.\(results\)/);
  });

  it('posts only the bounded caller envelope with the three context headers', () => {
    expect(commit).toContain('supportNativeCommandReceipt');
    for (const header of [
      "'x-erpx-context-company': actor.companyId",
      "'x-erpx-context-user': actor.userId",
      "'x-erpx-context-assignment': actor.assignmentId",
    ]) expect(commit).toContain(header);
    for (const field of [
      'operation: receipt.operation',
      'recordId: receipt.recordId',
      'requestHash: receipt.requestHash',
      'result: receipt.result',
      'authority: receipt.authority',
    ]) expect(commit).toContain(field);
    expect(commit).toContain('/support/native-command');
    expect(commit).toMatch(/64 \* 1024/);
    expect(commit).toMatch(/16 \* 1024/);
    expect(commit).toMatch(/\^\[0-9a-f\]\{64\}\$/);
    expect(commit).toMatch(/ERPX_NATIVE_SUPPORT_COMMAND_CONFIG/);
    expect(commit).toMatch(/NATIVE_SUPPORT_COMMAND_UNAVAILABLE/);
  });

  it('admits one bounded envelope and requires exact signed-in context', () => {
    expect(route).toMatch(/#\[serde\(rename_all = "camelCase", deny_unknown_fields\)\]/);
    expect(route).toMatch(/pub operation: String/);
    expect(route).toMatch(/pub record_id: String/);
    expect(route).toMatch(/pub request_hash: String/);
    expect(route).toMatch(/pub result: Value/);
    expect(route).toMatch(/pub authority: Value/);
    expect(route).toMatch(/const BODY_LIMIT: usize = 256 \* 1024/);
    expect(route).toMatch(/"\/api\/v1\/holdings\/\{holding_slug\}\/support\/native-command"/);
    expect(route).toMatch(/OriginPolicy::Required/);
    expect(route).toMatch(/admit\(&command\)\?/);
    expect(route).toMatch(/"x-erpx-context-company"/);
    expect(route).toMatch(/"x-erpx-context-user"/);
    expect(route).toMatch(/"x-erpx-context-assignment"/);
    expect(route).toMatch(/command\.operation\.len\(\) > 180/);
    expect(route).toMatch(/command\.record_id\.len\(\) > 200/);
    expect(route).toMatch(/command\.request_hash\.len\(\) != 64/);
    expect(route).toMatch(/64 \* 1024/);
    expect(route).toMatch(/16 \* 1024/);
    expect(index(route, /selected_target\(/)).toBeLessThan(index(route, /parse_command\(/));
    expect(index(route, /require_context\(/)).toBeLessThan(index(route, /admit\(&command\)/));
  });

  it('writes only the caller ledger in one serializable native unit', () => {
    for (const table of ['command_receipts', 'audit_events', 'outbox_events'])
      expect(ledger).toContain(`INSERT INTO ${table}`);
    expect(ledger).toMatch(/ON CONFLICT\(command_id\) DO UPDATE SET command_id=excluded\.command_id/);
    expect(ledger).toMatch(/RETURNING request_hash/);
    expect(ledger).toMatch(/stored != command\.request_hash/);
    expect(ledger).toMatch(/IDEMPOTENCY_CONFLICT/);
    expect(ledger).toMatch(/TransactionOptions::default\(\)/);
    expect(ledger).toMatch(/BEGIN ISOLATION LEVEL SERIALIZABLE|PgUnitOfWork/);
    expect(ledger).not.toMatch(/INSERT INTO (?!command_receipts|audit_events|outbox_events)/);
  });

  it('mounts one router per registered Holding with the holding pool', () => {
    expect(mount).toMatch(/native_support_command_router/);
    expect(mount).toMatch(/PgSupportNativeCommandBackend::new/);
    expect(mount).toMatch(/pools\[i \+ 1\]\.clone\(\)/);
    expect(mount).toMatch(/Arc::new\(SystemAccountClock\)/);
    expect(mount).toMatch(/PRIVATE_API_SUPPORT_NATIVE_COMMAND_INVALID/);
  });

  it('pins the narrowed ReadPlan shape and the held three-site inventory', () => {
    for (const text of ['BIND_COUNTS', 'LOCK_BIND_COUNTS', 'GUARD_BIND_COUNTS', 'BINDS_INVALID'])
      expect(readBridge).not.toContain(text);
    expect(readBridge).not.toContain('SELECT');
    expect(commit).not.toContain('SELECT');
    expect(readBridge).toMatch(/return \{ values: plan\.values, results: result\.results \}/);
    expect(readBridge).not.toMatch(/return \{ sql: plan\.sql/);
    expect(metricsBridge).toMatch(/let plan: \{ values: readonly unknown\[\]; results: RawMetricRow\[\] \};/);
    expect(metricsBridge).not.toMatch(/let plan: \{ sql: string;/);
    expect(metricsBridge).toContain('const { values, results: raw } = plan;');
    const occurrences = (s: string) => s.split('.sql').length - 1;
    expect(occurrences(readBridge) + occurrences(commit)).toBe(3);
  });

  it('pins the remaining four audit hits and the held transport inventory', () => {
    const count = (s: string): number =>
      [...s.matchAll(/\b(?:SELECT|INSERT\s+INTO|UPDATE\s+[^\s]+\s+SET|DELETE\s+FROM|TRUNCATE|LOCK\s+TABLE|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory_xact_lock|BEGIN|COMMIT|ROLLBACK|SAVEPOINT|RELEASE\s+SAVEPOINT|SET\s+(?:LOCAL\s+)?)\b/gi)].length;
    expect(count(runtime)).toBe(1);
    expect(count(commit)).toBe(0);
    expect(count(serviceAccess)).toBe(0);
    expect(count(portalSources)).toBe(0);
    expect(count(appCommand)).toBe(1);
    expect(count(appServiceAccess)).toBe(2);
    expect(runtime).toContain('commit: async');
    expect(runtime).toContain('inside the native call');
    expect(runtime).not.toContain('inside the native commit');
    expect(commit).toContain('Native Support finalize.');
    expect(commit).not.toContain('Native Support commit.');
    expect(serviceAccess).toContain('team-collection');
    expect(serviceAccess).not.toContain('team-set');
    expect(portalSources).toContain('binding-id collection');
    expect(portalSources).not.toContain('binding-id set');
    expect(appCommand).toContain('commit(command: SupportCommand');
    expect(appServiceAccess).toContain('Select an active branch.');
    expect(appServiceAccess).toContain('Select a department in this branch.');
    expect(commit.split('executeCommand').length - 1).toBe(1);
    expect(commit).not.toMatch(/\bexecuteCommand\s*\(/);
    for (const text of [runtime, commit, serviceAccess, portalSources, appCommand, appServiceAccess])
      expect(text).not.toMatch(/\bSELECT\b/);
    const occurrences = (s: string) => s.split('.sql').length - 1;
    expect(occurrences(readBridge)).toBe(2);
    expect(occurrences(commit)).toBe(1);
    expect(readBridge).toContain("typeof statement.sql !== 'string'");
    expect([...readBridge.matchAll(/return \{ plan: \{ sql: statement\.sql, values: statement\.values \} \};/g)]).toHaveLength(1);
  });

  it('pins the terminal classified retention (discriminator, boundary producers, totals)', () => {
    const count = (s: string): number =>
      [...s.matchAll(/\b(?:SELECT|INSERT\s+INTO|UPDATE\s+[^\s]+\s+SET|DELETE\s+FROM|TRUNCATE|LOCK\s+TABLE|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory_xact_lock|BEGIN|COMMIT|ROLLBACK|SAVEPOINT|RELEASE\s+SAVEPOINT|SET\s+(?:LOCAL\s+)?)\b/gi)].length;
    expect(commit).toContain("typeof candidate.run === 'function' && typeof candidate.sql !== 'string'");
    expect([...purchaseBoundary.matchAll(/async run</g)]).toHaveLength(2);
    expect(purchaseBoundary).not.toContain('__nativeWrite');
    expect(purchaseBoundary).not.toMatch(/\bsql\s*:/);
    expect(readBridge.split('__nativeWrite').length - 1).toBe(1);
    expect(count(readBridge)).toBe(0);
    expect(readBridge).toContain('permanent contract for reads, guards and locks');
    expect(commit).toContain('so this split stays classified in the terminal');
    const occurrences = (s: string) => s.split('.sql').length - 1;
    expect(occurrences(readBridge)).toBe(2);
    expect(occurrences(commit)).toBe(1);
    expect(occurrences(readBridge) + occurrences(commit)).toBe(3);
  });
});
