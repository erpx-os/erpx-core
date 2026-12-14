import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, 'adapters', f), 'utf8');
const adapter = src('messaging-attachment-purchases.ts');
const planner = src('notification_statement.rs');

const KINDS = [
  'messaging_attachment_witness_head',
  'messaging_attachment_witness_tail',
  'messaging_attachment_guard_head',
  'messaging_attachment_guard_room',
] as const;

describe('Messaging attachment purchase witness and guard', () => {
  it('all four retired SQL spans are owner-registered and read-only', () => {
    for (const kind of KINDS) {
      expect(planner).toContain(`"${kind}" =>`);
      const line = planner.split('\n').find(l => l.includes(`"${kind}" =>`))!;
      expect(line).not.toMatch(/INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|FOR\s+UPDATE|LOCK\s+TABLE/i);
    }
  });

  it('adapter composes owner bytes around the registered aggregates and scopes', () => {
    expect(adapter.match(/SELECT /g) ?? []).toHaveLength(0);
    // The witness/guard fragments remain registered for the witness read;
    // the guard statement itself moved to the native
    // messaging_attachment_guard kind with the joined runtime splice.
    for (const kind of KINDS) expect(planner).toContain(`"${kind}" =>`);
    expect(planner).toContain('"messaging_attachment_guard"');
    expect(adapter).toContain("nativeOwnerReadFirst<{id:string;company_id:string;witness:string}>(database,actor.companyId,'messaging_attachment_witness',[id,actor.companyId])");
    expect(adapter).toContain("nativeCollaborationGuard(database,scope.companyId,'messaging_attachment_guard',key,'messages-file-source',[scope.targetId,scope.companyId,scope.witness,...messagingRoomAccessArgs(actor),actor.companyId,actor.branchId,actor.departmentId,...current.args],{runtimePredicate:`${scheduledFeaturePredicate('message_file_source.company_id','collaboration')}${workforceAnd}${workforceHead}${current.where}${workforceClose}`})");
    expect(adapter).toContain("'workforce_actor_scope_exists_head'");
    expect(adapter).toContain("'messaging_attachment_workforce_and'");
    expect(adapter).toContain("'messaging_attachment_workforce_close'");
    expect(planner).toContain('"messaging_attachment_workforce_and" =>');
    expect(planner).toContain('"messaging_attachment_workforce_close" =>');
    expect(adapter).not.toContain('} AND ${workforceHead}');
    expect(adapter).not.toContain('${current.where})');
    expect(adapter).not.toContain('messaging_attachment_guard_head');
    expect(adapter).not.toContain('const source=');
    expect(adapter).toContain('[scope.targetId,scope.companyId,scope.witness,...messagingRoomAccessArgs(actor)');
  });

  it('keeps purchase commands, assertion fences and failure mapping untouched', () => {
    expect(adapter).toContain('purchaseCommandBoundary(database,mode,key');
    expect(adapter).toContain('nativeClearCommandAssertions(database, actor.companyId, key)');
    expect(adapter).toContain('MESSAGING_ATTACHMENT_CHANGED');
  });
});

describe('retirement:ts-statements', () => {
  it('drops 237 -> 234 with the purchase witness retired', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(237);
  });
});
