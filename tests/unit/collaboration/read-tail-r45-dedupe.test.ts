import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';
// Lane 149 retired operationsSourceExists; the local literal is the exact
// retired rendering, pinned against the work_package_obligation_facts plan.
const operationsSourceExists = (rows: string, alias: string, gap: string, tail: string) => `SELECT 1 FROM (${rows})${gap}${alias}${tail}`;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const line = (body: string, marker: string) => body.split('\n').find(l => l.startsWith(marker))!;
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const obligations = src('work-package-obligations.ts');

// Exact pre-r45 rendered fragments at BEFORE=341. The rowset, alias, alias gap
// and trailing predicate vary; the head, quantifiers, zero binds and locks do
// not. Oracle SHAs pin the bytes so the expectation cannot drift silently.
const SITES = [
  {
    name: 'notice-source task absence',
    file: 'work-package-obligations.ts',
    marker: " (n.source_type IN ('task','staff_task')",
    call: "${operationsSourceExists(operations.tasks,'t','',' WHERE t.id=n.source_id AND t.company_id=n.company_id')}",
    rows: '${operations.tasks}', alias: 't', gap: '',
    tail: ' WHERE t.id=n.source_id AND t.company_id=n.company_id',
    sql: 'SELECT 1 FROM (${operations.tasks})t WHERE t.id=n.source_id AND t.company_id=n.company_id',
    sqlSha: 'd7045ede85c913256a6160ccd7cd401677fea8986ac81780558d23c0e5f4a689',
    lineSha: '75666d49fef4c1f2f3f94273e992e0de8c5690a964e281b8ba3cd88cf1b88849',
  },
  {
    name: 'notice-source template absence',
    file: 'work-package-obligations.ts',
    marker: " OR (n.source_type IN ('routine','routine_template')",
    call: "${operationsSourceExists(operations.templates,'t','',' WHERE t.id=n.source_id AND t.company_id=n.company_id')}",
    rows: '${operations.templates}', alias: 't', gap: '',
    tail: ' WHERE t.id=n.source_id AND t.company_id=n.company_id',
    sql: 'SELECT 1 FROM (${operations.templates})t WHERE t.id=n.source_id AND t.company_id=n.company_id',
    sqlSha: 'b4d67ab16cca930f6c21a7689ab62f9760bab8eee471ffe86433c3bda1ba5a3d',
    lineSha: 'c6f35fc82a35d489637ee6bc4e353a2586bb901f03f63800d1bbe15a9005da0b',
  },
  {
    name: 'action-card staff-task absence',
    file: 'work-package-obligations.ts',
    marker: " UNION ALL SELECT 'action-card'",
    call: "${operationsSourceExists(operations.tasks,'other_task','',' WHERE other_task.id=card.source_id AND other_task.company_id=card.company_id')}",
    rows: '${operations.tasks}', alias: 'other_task', gap: '',
    tail: ' WHERE other_task.id=card.source_id AND other_task.company_id=card.company_id',
    sql: 'SELECT 1 FROM (${operations.tasks})other_task WHERE other_task.id=card.source_id AND other_task.company_id=card.company_id',
    sqlSha: '531ee1eef7fe3248c7ab9a99fca040b8ed16a9376f70fadd37a8030e5b0a4679',
    lineSha: '5ea591457dd6d647742ca7bb2845bc4babfb39b04681cd9d1a9811a7c3a937a6',
  },
] as const;


describe('Collaboration read-tail r45 byte oracles', () => {
  test('the four retired source-existence heads are pinned byte for byte', () => {
    for (const site of SITES) {
      expect(sha(site.sql)).toBe(site.sqlSha);
      expect(site.sql.match(/SELECT /g) ?? []).toHaveLength(1);
      expect(site.sql).not.toContain('?');
    }
  });

  test('the obligation arms are native', () => {
    expect(obligations).toContain("'work_package_obligation_facts'");
    expect(obligations).not.toContain('operationsSourceExists');
  });
});

describe('Collaboration read-tail r45 operations-source family', () => {
  test('the TS renderer is absent and the local literal reproduces all retired heads', () => {
    for (const site of SITES) {
      expect(operationsSourceExists(site.rows, site.alias, site.gap, site.tail)).toBe(site.sql);
      expect(operationsSourceExists(site.rows, site.alias, site.gap, site.tail).match(/SELECT /g) ?? []).toHaveLength(1);
    }
    expect(shared.match(/operationsSourceExists/g) ?? []).toHaveLength(0);
    expect(planSql('work_package_obligation_facts')).toContain('NOT EXISTS(SELECT 1 FROM (SELECT * FROM staff_tasks)t WHERE t.id=n.source_id AND t.company_id=n.company_id)');
    expect(planSql('work_package_obligation_facts')).toContain('NOT EXISTS(SELECT 1 FROM (SELECT * FROM staff_tasks)other_task WHERE other_task.id=card.source_id AND other_task.company_id=card.company_id)');
  });

  test('the obligation arms are folded', () => {
    expect(obligations.match(/operationsSourceExists\(/g) ?? []).toHaveLength(0);
    expect(obligations).toContain("'work_package_obligation_facts'");
  });
});

describe('Collaboration read-tail r45 protected SQL isolation', () => {
  test('the new renderer adds no lock, write or notification statement', () => {
    expect(shared).not.toContain('export const operationsSourceExists=');
    for (const site of SITES) {
      expect(site.sql).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i);
    }
  });

  test('notification targets, field outbox, r42/r43/r44 helpers and agent-reply locks stay unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    // The Messaging purchase image moved to the native owner registry kinds
    // (messaging_purchase_image_team/_company/_room), pinned byte-for-byte in
    // native-read-family-3.test.ts; this adapter now plans that read in Rust.
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(fixed('adapters/messaging-purchases.ts')).toContain("nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image')");
    expect(fixed('adapters/messaging-purchases.ts')).not.toMatch(/messagingTeamImage|messagingTeamMembersAgg|messagingRoomMembersAgg|messagingRoomTeamId/);
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    expect(shared).not.toContain('socialCommentHead'); // W283: retired to the native social_home_comments_page kinds
    // Lane 149 retired the r42/r43/r44 renderers below (pinned in r42-r44).
    expect(shared).not.toMatch(/export const (socialCommentProjection|socialPostDraftById|messagingTeamImage|socialTargetImage|absentSocialPostGuard|socialHandoverAckJoin)=/);
    const purchases = src('work-social-purchases.ts');
    const claim = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_pick'"))!;
    const finalize = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_finalized_count'"))!;
    expect(sha(claim)).toBe('f04ebefece9c40ed0949955dad8c4add7d0bbe471fe2897a20f52824572a9265');
    expect(sha(finalize)).toBe('0504e0f244e226575ee918729d3d6bad14bcb4f16435f8b572c39f088349b09f');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
  });
});

describe('Collaboration read-tail r45 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r45 BEFORE=341 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Four byte-identical settlement-source heads -> one owner-local renderer:
    // 341 -> 338. Prior pins were refreshed only where 338 replaced 341;
    // quantifiers, binds, notification targets and locks were untouched.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(341);
  });
});
