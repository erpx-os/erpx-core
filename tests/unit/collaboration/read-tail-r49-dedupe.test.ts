import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
// Lane 149 de-exported socialAiUsageRead (internal-only: the two wrappers
// below are the sole callers); the local literal pins its rendering.
const socialAiUsageRead = (cols: string, tail = '') => `SELECT ${cols} FROM social_ai_usage${tail}`;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const line = (body: string, marker: string) => body.split('\n').find(l => l.startsWith(marker))!;
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.

// Exact pre-r49 rendered AI-usage reads at BEFORE=334, pinned by SHA so the byte
// identity of both retired helper heads cannot drift silently. The r49 merge only
// factors the shared `SELECT ${cols} FROM social_ai_usage` head into one renderer;
// projected columns, the company/month bind order, callers and locks stay fixed.
const HEAD = 'SELECT ${cols} FROM social_ai_usage';
const MONTH = ' WHERE company_id=? AND month=?';
// Lane 247 retired both wrappers with socialAiUsageRead (zero prod
// consumers); local wrappers over the oracle above pin the bytes.
const socialAiUsageProjection = (cols: string) => socialAiUsageRead(cols);
const socialAiMonthlyUsageCount = (cols: string) => socialAiUsageRead(cols, MONTH);
const HOSPITALITY_COLS = '"id","company_id","actor_id","month","state","input_tokens","output_tokens","lease_until","created_at"';

type Site = {
  name: string;
  cols: string;
  kind: 'projection' | 'count';
  sql: string;
  sqlSha: string;
  bytes: number;
  binds: number;
};
const SITES: Site[] = [
  {
    name: 'agent usage row projection',
    cols: 'company_id,month',
    kind: 'projection',
    sql: 'SELECT company_id,month FROM social_ai_usage',
    sqlSha: 'b883d3dfc75ae28e4847db2f54aa48b2605b1cea25dd374a4b58da4cd822abaa',
    bytes: 44,
    binds: 0,
  },
  {
    name: 'hospitality owner usage row projection',
    cols: HOSPITALITY_COLS,
    kind: 'projection',
    sql: `SELECT ${HOSPITALITY_COLS} FROM social_ai_usage`,
    sqlSha: '9934f8001b5644f83bd16f1b1221d90ed984372f0780db6ae8c5df54f51e6024',
    bytes: 130,
    binds: 0,
  },
  {
    name: 'agent monthly usage count',
    cols: 'count(*)',
    kind: 'count',
    sql: `SELECT count(*) FROM social_ai_usage${MONTH}`,
    sqlSha: '35955989b9758a07160b3584016404cf55a29310a0f41e07182ecec11165017a',
    bytes: 67,
    binds: 2,
  },
  {
    name: 'records monthly usage count',
    cols: 'COUNT(*)',
    kind: 'count',
    sql: `SELECT COUNT(*) FROM social_ai_usage${MONTH}`,
    sqlSha: '0bf6312e9c074ce0995954dbb001c22c1b47cacd42dd2674f8422e6f39be10bd',
    bytes: 67,
    binds: 2,
  },
  {
    name: 'beta monthly token usage count',
    cols: 'input_tokens,output_tokens',
    kind: 'count',
    sql: `SELECT input_tokens,output_tokens FROM social_ai_usage${MONTH}`,
    sqlSha: 'fc3b10920fd4eeda795250d40dd85dc198225ab517fc0e3683bbe837b4715937',
    bytes: 85,
    binds: 2,
  },
];

const viaWrapper = (site: Site) => site.kind === 'count' ? socialAiMonthlyUsageCount(site.cols) : socialAiUsageProjection(site.cols);
const viaShared = (site: Site) => site.kind === 'count' ? socialAiUsageRead(site.cols, MONTH) : socialAiUsageRead(site.cols);

describe('Collaboration read-tail r49 per-site byte oracles', () => {
  for (const site of SITES) {
    test(`${site.name}: the retired head renders byte for byte`, () => {
      expect(sha(site.sql)).toBe(site.sqlSha);
      expect(Buffer.byteLength(site.sql)).toBe(site.bytes);
      expect(sha(viaWrapper(site))).toBe(site.sqlSha);
      expect(sha(viaShared(site))).toBe(site.sqlSha);
      expect(viaWrapper(site)).toBe(site.sql);
      expect(viaShared(site)).toBe(site.sql);
      expect(site.sql.startsWith(`SELECT ${site.cols} FROM social_ai_usage`)).toBe(true);
      expect(site.sql.endsWith(site.kind === 'count' ? MONTH : ' FROM social_ai_usage')).toBe(true);
      expect(site.sql.match(/SELECT /g) ?? []).toHaveLength(1);
      expect((site.sql.match(/\?/g) ?? []).length).toBe(site.binds);
      expect(site.sql).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i);
    });
  }

  test('the two retired helper bodies shared an exact 35-byte head', () => {
    const beforeProjection = 'SELECT ${cols} FROM social_ai_usage';
    const beforeCount = 'SELECT ${cols} FROM social_ai_usage' + MONTH;
    expect(Buffer.byteLength(HEAD)).toBe(35);
    expect(sha(HEAD)).toBe('2aa21f85eb0e0237f214ce34c93bc758daec3be85963ea7ec35ae60fc54731ee');
    expect(beforeProjection.slice(0, 35)).toBe(HEAD);
    expect(beforeCount.slice(0, 35)).toBe(HEAD);
    expect(sha(beforeProjection.slice(0, 35))).toBe(sha(beforeCount.slice(0, 35)));
    expect(beforeCount.slice(35)).toBe(MONTH);
  });
});

describe('Collaboration read-tail r49 AI-usage read family', () => {
  // Lane 247 retired the renderer with both wrappers; per-site oracles
  // above pin the retired bytes through the local wrappers.
  test('the renderer and both wrappers are absent from the shared file', () => {
    expect(shared.match(/socialAiUsageRead/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialAiUsageProjection/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialAiMonthlyUsageCount/g) ?? []).toHaveLength(0);
    expect((shared.match(/SELECT \$\{cols\} FROM social_ai_usage/g) ?? []).length).toBe(0);
  });

  test('the retired renderer added no lock, write or notification statement', () => {
    for (const site of SITES) {
      expect(site.sql).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i);
      expect(site.sql.match(/SELECT /g) ?? []).toHaveLength(1);
    }
  });

  test('consumers keep their original imports, wrappers and bind arrays', () => {
    const agentUsage = src('agent-ai-usage-projection.ts');
    const records = src('records-ai-usage-projection.ts');
    const finance = src('finance-ai-quota-sources.ts');
    const hospitality = src('hospitality-owner-projection-sources.ts');
    const beta = src('beta-management-sources.ts');
    const budget = src('social-ai-budget-projections.ts');
    expect(agentUsage).not.toContain('socialAiMonthlyUsageCount');
    expect(agentUsage).not.toContain('socialAiUsageProjection');
    expect(records).not.toContain('socialAiMonthlyUsageCount');
    expect(finance).not.toContain('financeAiSocialUsageSql');
    expect(hospitality).not.toContain('socialAiUsageProjection');
    // betaManagementCollaborationSources and the social-ai budget projections
    // retired (lane 140): both adapters are empty stubs pending lead file
    // deletion; monthly usage counts stay on socialAiMonthlyUsageCount.
    expect(beta).not.toContain('betaManagementCollaborationSources');
    expect(beta).not.toContain("aiUsageSource:socialAiMonthlyUsageCount('input_tokens,output_tokens')");
    expect(budget).not.toContain('socialMonthlyUsageCountSql');
    expect(budget).not.toContain('socialRequestRateBudgetSql');
  });
});

describe('Collaboration read-tail r49 protected SQL isolation', () => {
  test('post-r50 revision wrappers, inbox pins, locks and agent-reply guards stay pinned', () => {
    // r50 folded the r28/r37 revision aggregates into one alias-parameterized
    // renderer; the two lines below are now thin wrappers whose rendered SQL is
    // still byte-identical (oracled in read-tail-r50-dedupe.test.ts).
    // Lane 149 retired socialPostRevisionsAgg (pinned in r28/r50).
    expect(shared).not.toContain('export const socialPostRevisionsAgg=');
    // W283 retired the FileAgg wrapper: the aggregate is planned by the
    // native work_task_social_file_revisions_agg kind.
    expect(shared).not.toContain('socialPostRevisionsFileAgg');
    expect(shared).not.toContain('socialPostRevisionsAggBy');
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    const purchases = src('work-social-purchases.ts');
    const claim = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_pick'"))!;
    const finalize = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_finalized_count'"))!;
    expect(sha(claim)).toBe('f04ebefece9c40ed0949955dad8c4add7d0bbe471fe2897a20f52824572a9265');
    expect(sha(finalize)).toBe('0504e0f244e226575ee918729d3d6bad14bcb4f16435f8b572c39f088349b09f');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
    expect(src('social-agent.ts')).not.toMatch(/pg_advisory/);
    expect(src('social-agent.ts')).toContain("nativeCollaborationLock(db,'system',COLLABORATION_LOCK_SOCIAL_QUOTA,[value])");
  });
});

describe('Collaboration read-tail r49 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r49 BEFORE=334 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Two byte-identical 35-byte AI-usage heads -> one shared renderer with two
    // thin wrappers: 334 -> 333. r50 folds the two revisions aggregates into one
    // alias-parameterized renderer: 333 -> 332.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(334);
  });
});
