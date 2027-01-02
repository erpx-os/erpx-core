import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, it, expect } from 'vitest';

const src = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8');

const legal = (name: string): string =>
  src(`../../../modules/legal/server/src/adapters/legal/${name}.ts`);

const commit = src('../../../modules/legal/server/src/adapters/native-legal-command.ts');
const route = src('../../../modules/legal/server/src/adapters/native_command_http.rs');
const ledger = src('../../../modules/legal/server/src/adapters/native_command_pg.rs');
const mount = src('../../../platform/composition/src/native_lane_mounts.rs');

/** The 13 reachable owner adapters that previously invoked executeCommand. */
const sites = [
  'governance',
  'executed-copies',
  'processing',
  'trust',
  'retention',
  'law-corpus',
  'operations',
  'jobs',
  'features',
  'documents',
  'references',
  'service',
  'signing',
];

const index = (source: string, pattern: RegExp): number => {
  const at = source.search(pattern);
  if (at < 0) throw new Error(`missing ${pattern}`);
  return at;
};

describe('native Legal workflow receipt ledger', () => {
  it('removes every reachable TypeScript executeCommand writer', () => {
    for (const name of sites) {
      const source = legal(name);
      expect(source, name).not.toMatch(/\bexecuteCommand\s*\(/);
      expect(source, name).toMatch(/nativeLegalCommandCommit\(/);
      expect(source, name).toMatch(/from "\.\.\/native-legal-command"/);
    }
    expect(commit).not.toMatch(/\bexecuteCommand\s*\(/);
    expect(commit).toMatch(/import \{ replayCommand \} from ['"]@erpx\/workflow-server\/public\/commands['"]/);
  });

  it('keeps replay and every caller guard ahead of the native ledger write', () => {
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
    const receipt = index(commit, /legalNativeCommandReceipt\(actor, key, now, \{/);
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
    expect(commit).toContain('legalNativeCommandReceipt');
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
    expect(commit).toContain('/legal/native-command');
    expect(commit).toMatch(/64 \* 1024/);
    expect(commit).toMatch(/16 \* 1024/);
    expect(commit).toMatch(/\^\[0-9a-f\]\{64\}\$/);
    expect(commit).toMatch(/ERPX_NATIVE_LEGAL_COMMAND_CONFIG/);
    expect(commit).toMatch(/NATIVE_LEGAL_COMMAND_UNAVAILABLE/);
  });

  it('admits one bounded envelope and requires exact signed-in context', () => {
    expect(route).toMatch(/#\[serde\(rename_all = "camelCase", deny_unknown_fields\)\]/);
    expect(route).toMatch(/pub operation: String/);
    expect(route).toMatch(/pub record_id: String/);
    expect(route).toMatch(/pub request_hash: String/);
    expect(route).toMatch(/pub result: Value/);
    expect(route).toMatch(/pub authority: Value/);
    expect(route).toMatch(/const BODY_LIMIT: usize = 256 \* 1024/);
    expect(route).toMatch(/"\/api\/v1\/holdings\/\{holding_slug\}\/legal\/native-command"/);
    expect(route).toMatch(/CommandKey::new/);
    expect(route).toMatch(/origin != Some\(target_origin\)/);
    expect(route).toMatch(/admit\(&command\)\?/);
    expect(route).toMatch(/"x-erpx-context-company"/);
    expect(route).toMatch(/"x-erpx-context-user"/);
    expect(route).toMatch(/"x-erpx-context-assignment"/);
    expect(route).toMatch(/command\.operation\.chars\(\)\.count\(\) > 180/);
    expect(route).toMatch(/command\.record_id\.chars\(\)\.count\(\) > 200/);
    expect(route).toMatch(/command\.request_hash\.chars\(\)\.count\(\) != 64/);
    expect(route).toMatch(/64 \* 1024/);
    expect(route).toMatch(/16 \* 1024/);
    expect(index(route, /selected_target\(&state\.targets/)).toBeLessThan(index(route, /parse_command\(request, &target\.origin/));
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
    expect(mount).toMatch(/native_legal_command_router/);
    expect(mount).toMatch(/PgLegalNativeCommandBackend::new/);
    expect(mount).toMatch(/pools\[i \+ 1\]\.clone\(\)/);
    expect(mount).toMatch(/Arc::new\(SystemAccountClock\)/);
    expect(mount).toMatch(/PRIVATE_API_LEGAL_NATIVE_COMMAND_INVALID/);
  });
});
