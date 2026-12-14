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
});
