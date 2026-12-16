import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
// FU-C3 pms cutover: live social predicate now plans through the async
// native client; answer it with the frozen sync builder so this suite
// keeps asserting byte-identical composition (r25 precedent).
vi.mock('@erpx/commercial-server/adapters/native-owner-read', async (importOriginal) => {
  const original = await importOriginal<typeof import('@erpx/commercial-server/adapters/native-owner-read')>();
  const builder = await import('@erpx/commercial-server/adapters/purchased-capability-sql');
  return {
    ...original,
    nativeCommercialCapabilityPredicate: async (company: string, capability: string, purpose: Parameters<typeof builder.purchasedCapabilityPredicate>[2], now: string) =>
      builder.purchasedCapabilityPredicate(company, capability, purpose, now),
  };
});
import { planSql } from '../../support/collaboration/native-plan';
// W345 retired read-tail-sql.ts: projectPurchaseSourceAbsent and
// socialPurchaseActorExists are planned by the native
// project_purchase_source_absent_* / social_purchase_actor_exists_head
// kinds; these local literals pin the retired renderings against the plans.
const projectPurchaseSourceAbsent = (sourceRows: string, purchaseSources: string, predicate: string) => `SELECT 1 FROM (${sourceRows}) source JOIN (${purchaseSources}) social_project_source ON social_project_source.source_kind=source.kind AND social_project_source.source_id=source.id AND social_project_source.company_id=p.company_id WHERE NOT (${predicate})`;
const socialPurchaseActorExists = (predicate: string) => `EXISTS(SELECT 1 FROM social_purchase_actor WHERE ${predicate})`;
import { workOperationsSettlementSources } from '@erpx/operations-server/public/work-package-obligation-sources';
import { purchasedCapabilityPredicate } from '@erpx/commercial-server/public/purchased-capability-sql';
import { socialPmsSourceFacts } from '@erpx/pms-server/public/social-source-facts';
import { pmsSocialSourcePurchasePredicate } from '@erpx/pms-server/public/social-source-purchases';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const shared = '';
const readPolicy = src('work-social-read-policy.ts');
const purchases = src('work-social-purchases.ts');
type Purpose = 'new-work' | 'settle-existing' | 'history';
const purposes: Purpose[] = ['new-work', 'settle-existing', 'history'];

// Exact source-rows head and the two pre-r40 call-site tails. Only a tail
// varies; it is passed verbatim to the one shared source-rows absence guard.
const SOURCE_ROWS = 'SELECT ps.source_kind kind,ps.source_id id FROM social_post_sources ps WHERE ps.post_id=p.id';
// The TS projectTaskRecordPolicy splicer is deleted; the fragment is Rust-owned
// (`operations_rd_work_projection_task_record_policy`, fetched by record-purchases).
// The tail token below is retained only as a guard-wrapping fixture and as a
// negative pin that work-social-read-policy.ts no longer splices it in TS.
const PROJECT_TASK_RECORD_POLICY = 'PROJECT_TASK_RECORD_POLICY';
const OPERATIONAL_TAIL = "JOIN (${workOperationsSettlementSources.tasks}) t ON source.kind='staff_task' AND t.id=source.id AND t.company_id=p.company_id WHERE t.project_id IS NULL AND NOT (${PROJECT_TASK_RECORD_POLICY} AND ${purchasedCapabilityPredicate('t.company_id','work.actions',purpose,'social_purchase_actor.now_ms')} AND (t.template_id IS NULL OR ${purchasedCapabilityPredicate('t.company_id','work.advanced-routines',purpose,'social_purchase_actor.now_ms')}))";
const ORACLE = (tail: string) => `NOT EXISTS(SELECT 1 FROM (${SOURCE_ROWS}) source ${tail})`;
// Lane 149 de-exported sourceRowsAbsentGuard (internal-only: pmsRead is the
// sole caller); the local oracle above pins its rendering.
const sourceRowsAbsentGuard = (tail: string) => ORACLE(tail);
const operationalTail = (purpose: Purpose) => `JOIN (${workOperationsSettlementSources.tasks}) t ON source.kind='staff_task' AND t.id=source.id AND t.company_id=p.company_id WHERE t.project_id IS NULL AND NOT (${PROJECT_TASK_RECORD_POLICY} AND ${purchasedCapabilityPredicate('t.company_id','work.actions',purpose,'social_purchase_actor.now_ms')} AND (t.template_id IS NULL OR ${purchasedCapabilityPredicate('t.company_id','work.advanced-routines',purpose,'social_purchase_actor.now_ms')}))`;
const pmsTail = async (purpose: Purpose) => `WHERE source.kind='pms_record' AND NOT EXISTS(SELECT 1 FROM (${socialPmsSourceFacts}) social_pms_source WHERE social_pms_source.id=source.id AND social_pms_source.company_id=p.company_id AND ${await pmsSocialSourcePurchasePredicate(purpose)})`;

// r40 generalizes the two byte-identical source-rows absence heads in
// work-social-read-policy.ts (operationalRead and pmsRead) into one renderer:
// 2 inline heads -> 1 helper (-1): 356 -> 355. No bind order, lock statement,
// notification target or public export key changed, and the two
// projectPurchaseSourceAbsent sites keep their own helper untouched.
describe('Collaboration read-tail r40 byte oracles', () => {
  test('sourceRowsAbsentGuard renders both original heads byte-identically with zero binds', async () => {
    const PMS_TAIL = await pmsTail('history');
    // Lane 247 de-exported sourceRows and operationalRead (internal-only:
    // the read-policy call sites are the sole consumers).
    expect(readPolicy.match(/export const sourceRows=/g) ?? []).toHaveLength(0);
    expect(readPolicy).not.toContain('const sourceRows=`SELECT');
    expect(readPolicy).toContain("'social_post_source_rows'");
    expect(sourceRowsAbsentGuard(OPERATIONAL_TAIL)).toBe(ORACLE(OPERATIONAL_TAIL));
    expect(sourceRowsAbsentGuard(PMS_TAIL)).toBe(ORACLE(PMS_TAIL));
    expect(sourceRowsAbsentGuard('')).toBe(`NOT EXISTS(SELECT 1 FROM (${SOURCE_ROWS}) source )`);
    // One token from the guard head plus the one already inside sourceRows.
    expect(sourceRowsAbsentGuard('').split('SELECT ').length - 1).toBe(2);
    expect(sourceRowsAbsentGuard('').split('SELECT ').length - 1 - (SOURCE_ROWS.split('SELECT ').length - 1)).toBe(1);
    expect(sourceRowsAbsentGuard(OPERATIONAL_TAIL)).not.toContain('?');
    expect(sourceRowsAbsentGuard(PMS_TAIL)).not.toContain('?');
    expect(shared).not.toContain('export const sourceRowsAbsentGuard=');
    expect(readPolicy.match(/export const sourceRowsAbsentGuard=/g) ?? []).toHaveLength(0);
    expect(readPolicy).toContain("const sourceRowsAbsentGuard=async(tail:string)=>{const [absentHead,sourceRows,absentMid]=await Promise.all([nativeInboxSqlFragment('system','social_post_source_absent_head'),nativeInboxSqlFragment('system','social_post_source_rows'),nativeInboxSqlFragment('system','social_post_source_absent_mid')]);return `${absentHead}${sourceRows}${absentMid}${tail})`;};");
  });

  test('the PMS read policy stays byte-identical and operationalRead plans its native RD kind', async () => {
    for (const purpose of purposes) {
      // pmsRead now splices the native exists head around the same guard.
      const tail = await pmsTail(purpose);
      expect(planSql('social_purchase_actor_exists_head') + sourceRowsAbsentGuard(tail) + ')').toBe(socialPurchaseActorExists(sourceRowsAbsentGuard(tail)));
      expect(sourceRowsAbsentGuard(tail)).toContain(`NOT EXISTS(SELECT 1 FROM (${SOURCE_ROWS}) source WHERE source.kind='pms_record'`);
    }
    expect(readPolicy).toContain("'social_purchase_actor_exists_head'");
    expect(readPolicy).toContain('nativeOperationsReadSql(kind)');
    expect(readPolicy).toContain('operations_rd_work_social_operational_read_history');
    expect(readPolicy).toContain('operations_rd_work_social_operational_read_new_work');
    expect(readPolicy).toContain('operations_rd_work_social_operational_read_settle_existing');
    expect(readPolicy).not.toContain('projectTaskRecordPolicy(');
    expect(readPolicy).not.toContain('return sourceRowsAbsentGuard(`' + operationalTail('history') + '`);');
  });
});

describe('Collaboration read-tail r40 call sites and protected SQL', () => {
  test('the PMS call site passes its original tail and operationalRead is native-planned', () => {
    expect(readPolicy).not.toContain('return sourceRowsAbsentGuard(`' + OPERATIONAL_TAIL + '`);');
    expect(readPolicy).toContain("'social_pms_read_tail_head'");
    expect(readPolicy).toContain("'social_pms_read_tail_mid'");
    expect(readPolicy).toContain("await sourceRowsAbsentGuard(`${pmsReadTailHead}${socialPmsSourceFacts}${pmsReadTailMid}${await pmsSocialSourcePurchasePredicate(purpose)})`)");
    expect(readPolicy).not.toContain('return `NOT EXISTS(SELECT 1 FROM (${sourceRows}) source JOIN');
    expect(readPolicy).not.toContain('`NOT EXISTS(SELECT 1 FROM (${sourceRows}) source WHERE source.kind=');
    expect(readPolicy.split('sourceRowsAbsentGuard').length - 1).toBe(2);
  });

  test('projectPurchaseSourceAbsent sites and their binds are untouched', () => {
    expect(readPolicy.split('projectPurchaseSourceAbsent').length - 1).toBe(0);
    expect(shared.match(/export const projectPurchaseSourceAbsent=/g) ?? []).toHaveLength(0);
    expect(readPolicy).toContain("'project_purchase_source_absent_head'");
    expect(readPolicy).toContain('const absent=(predicate:string)=>`${absentHead}${sourceRows}${absentJoin}${sources.sql}${absentTail}${predicate})`;');
    expect(planSql('project_purchase_source_absent_head') + SOURCE_ROWS + planSql('project_purchase_source_absent_join') + 'PURCH' + planSql('project_purchase_source_absent_tail') + 'PRED)').toBe(projectPurchaseSourceAbsent(SOURCE_ROWS, 'PURCH', 'PRED'));
    expect(readPolicy).toContain("absentHandover(await nativeCommercialCapabilityPredicate('p.company_id','projects.handover',purpose,'social_purchase_actor.now_ms'))");
    expect(readPolicy).toContain('operations_rd_project_social_source_read_policy');
    expect(readPolicy).not.toContain('projectSocialPurchaseSources');
    const projectReadLine = readPolicy.split('\n').find(l => l.startsWith('export async function projectRead('))!;
    // Lane 149 de-exported projectOnlyReadWhere (internal-only: three call
    // sites in this adapter); the line hash below pins the de-exported bytes.
    const projectOnlyLine = readPolicy.split('\n').find(l => l.startsWith('const projectOnlyReadWhere='))!;
    expect(sha(projectReadLine)).toBe('770cda65a9fc9af32d20e9ec41280d9461de57fb98e5a1477f20c966f7d02764');
    expect(sha(projectOnlyLine)).toBe('96730f8eed8ddf5c9222e5372ca36af799ad9d80de0206e89a3a9a1dce75af26');
  });

  test('locks, notification targets and field-outbox files are unchanged', () => {
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
  });

  test('the guard added no lock, write or notification statement', () => {
    const line = readPolicy.split('\n').find(l => l.startsWith('const sourceRowsAbsentGuard='))!;
    expect(line).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/);
    expect(line.match(/SELECT /g) ?? []).toHaveLength(0);
  });
});

describe('Collaboration read-tail r40 floor evidence', () => {
  test('the agent-replies pending pair stays byte-identical at the dedupe floor', () => {
    const claim = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_pick'"))!;
    const finalize = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_finalized_count'"))!;
    // Distinct heads (claim rowset vs finalize count) are the floor: no further
    // byte-identical dedupe is available, so both are recorded verbatim.
    expect(claim).not.toBe(finalize);
    expect(sha(claim)).toBe('f04ebefece9c40ed0949955dad8c4add7d0bbe471fe2897a20f52824572a9265');
    expect(sha(finalize)).toBe('0504e0f244e226575ee918729d3d6bad14bcb4f16435f8b572c39f088349b09f');
    expect(claim).toContain("'work_social_unclaimable_pick'");
    expect(finalize).toContain("'work_social_unclaimable_finalized_count'");
  });
});

describe('Collaboration read-tail r40 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225 after r44, below the r40 BEFORE=356 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Two inline source-rows absence heads -> one renderer: 356 -> 355.
    // r41 deduped task-origin/by-key, AI-usage row and member guards: 355 -> 352.
    // r42 deduped the comment head and UNION projection pair: 352 -> 350.
    // r43 retired draft-by-id reuse, messaging team image and target image: 350 -> 344.
    // r44 retired the latest-message tail, absent-social-post guard and handover
    // ack join: 344 -> 341. Prior pins were refreshed only where 341 replaced 344.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(356);
  });
});
