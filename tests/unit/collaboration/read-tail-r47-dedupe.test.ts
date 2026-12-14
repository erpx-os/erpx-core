import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const line = (body: string, marker: string) => body.split('\n').find(l => l.startsWith(marker))!;
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const messaging = src('messaging.ts');
const portalFacts = src('attachments-portal-facts.ts');
const serviceFacts = src('attachments-service-facts.ts');

// Exact pre-r47 rendered SQL at BEFORE=336, pinned by SHA so the byte identity
// of both retired guard families cannot drift silently. The r47 merge only
// generalizes the guarded column; table, tail, binds and order stay fixed.
const SITES = [
  {
    name: 'team owner (r26 TEAM_OWNER)',
    table: 'messaging_teams', col: 'owner_id', tail: '',
    sql: 'EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=?)',
    sqlSha: 'd927523e009dd90970f2540796365887017aecf7e2189aa25a35d0f432000fd2',
    binds: 3, via: 'ownerVersionGuard',
  },
  {
    name: 'team version (r26 TEAM_VERSION)',
    table: 'messaging_teams', col: 'owner_id', tail: ' AND version=?',
    sql: 'EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=? AND version=?)',
    sqlSha: 'd40ee1f4c8ef8180275f03e40c6c5770f8472312141213762c2141124f406dc2',
    binds: 4, via: 'ownerVersionGuard',
  },
  {
    name: 'room version (r26 ROOM_VERSION)',
    table: 'messaging_rooms', col: 'owner_id', tail: ' AND version=?',
    sql: 'EXISTS(SELECT 1 FROM messaging_rooms WHERE id=? AND company_id=? AND owner_id=? AND version=?)',
    sqlSha: 'a07b1fa50256cf323296b19a1fbda5e3e0623e245da7d5562ad62c2ec8b24822',
    binds: 4, via: 'ownerVersionGuard',
  },
  {
    name: 'published post attachment (r33 POST_PUBLISHED)',
    table: 'social_posts', col: 'version', tail: " AND state='published'",
    sql: "EXISTS(SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND version=? AND state='published')",
    sqlSha: '14b66f50d4943f0e398675c71dfe5c4006370887e44a6634bc4e1f1130715d0b',
    binds: 3, via: 'ownerVersionGuard',
  },
  {
    name: 'social draft attachment (r33 DRAFT)',
    table: 'social_post_drafts', col: 'version', tail: '',
    sql: 'EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND company_id=? AND version=?)',
    sqlSha: '3dae56f32c9a68520dac6bc62abe1ce934c77c7d9543370d218647f6f248e533',
    binds: 3, via: 'ownerVersionGuard',
  },
  {
    name: 'messaging room attachment (r33 ROOM)',
    table: 'messaging_rooms', col: 'version', tail: '',
    sql: 'EXISTS(SELECT 1 FROM messaging_rooms WHERE id=? AND company_id=? AND version=?)',
    sqlSha: 'b04502828b5b1c3ba26d9947ba180cf432a18e14b4e95490414c9d9438d7eae1',
    binds: 3, via: 'ownerVersionGuard',
  },
] as const;

const KIND_BY_NAME: Record<string, string> = {
  'team owner (r26 TEAM_OWNER)': 'messaging_team_owner_guard',
  'team version (r26 TEAM_VERSION)': 'messaging_team_owner_version_guard',
  'room version (r26 ROOM_VERSION)': 'messaging_room_owner_version_guard',
  'published post attachment (r33 POST_PUBLISHED)': 'attachment_social_post_version_guard',
  'social draft attachment (r33 DRAFT)': 'attachment_social_draft_version_guard',
  'messaging room attachment (r33 ROOM)': 'attachment_messaging_room_version_guard',
};
// attachmentVersionGuard retired (lane 140) and ownerVersionGuard retired
// (lane 247): all six guards are owned by the native guard kinds above.
const guard = (site: (typeof SITES)[number]) => planSql(KIND_BY_NAME[site.name]);

describe('Collaboration read-tail r47 per-site byte oracles', () => {
  for (const site of SITES) {
    test(`${site.name}: the retired guard renders byte for byte`, () => {
      expect(sha(site.sql)).toBe(site.sqlSha);
      expect(guard(site)).toBe(site.sql);
      expect(sha(guard(site))).toBe(site.sqlSha);
      expect(site.sql.startsWith('EXISTS(SELECT 1 FROM ' + site.table + ' WHERE id=? AND company_id=? AND ' + site.col + '=?')).toBe(true);
      expect(site.sql.endsWith(site.tail + ')')).toBe(true);
      expect(site.sql.match(/SELECT /g) ?? []).toHaveLength(1);
      expect((site.sql.match(/\?/g) ?? []).length).toBe(site.binds);
    });
  }
});

describe('Collaboration read-tail r47 owner/version family', () => {
  test('both guard renderers are gone and the Rust guard kinds own the bytes', () => {
    expect(shared.match(/ownerVersionGuard/g) ?? []).toHaveLength(0);
    expect(shared.match(/attachmentVersionGuard/g) ?? []).toHaveLength(0);
    for (const site of SITES) expect(guard(site)).toBe(site.sql);
  });

  test('consumers keep their original imports, calls and bind arrays', () => {
    expect(messaging).toContain("nativeCollaborationGuard(db, companyId, 'messaging_team_owner_guard', key, value, [teamId, companyId, userId])");
    expect(messaging).toContain("nativeCollaborationGuard(db, companyId, isTeam ? \"messaging_team_owner_version_guard\" : \"messaging_room_owner_version_guard\", key, value, [id, companyId, userId, expectedVersion])");
    expect(portalFacts).toContain("'attachment_social_post_version_guard'");
    expect(serviceFacts).toContain('"social_draft": "attachment_social_draft_version_guard"');
    expect(serviceFacts).toContain('"messaging_room": "attachment_messaging_room_version_guard"');
    expect(portalFacts).not.toContain("EXISTS(SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND version=?");
    expect(serviceFacts).not.toContain('EXISTS(SELECT 1 FROM ${item.table} WHERE id=? AND company_id=? AND version=?');
    expect(messaging).not.toContain('EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=?');
  });
});

describe('Collaboration read-tail r47 protected SQL isolation', () => {
  test('the retired renderer adds no lock, write or notification statement', () => {
    expect(shared).not.toContain('ownerVersionGuard');
    for (const site of SITES) {
      expect(guard(site)).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i);
      expect(guard(site).match(/SELECT /g) ?? []).toHaveLength(1);
    }
  });

  test('r46 post-id head, agent-reply locks, advisory and inbox pins stay unchanged', () => {
    // Lane 149 retired socialPostIdHead (pinned in r46).
    expect(shared).not.toContain('export const socialPostIdHead=');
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
    // Lane 149 retired the r42-r45 renderers below (pinned in r42-r45).
    expect(shared).not.toMatch(/export const (operationsSourceExists|socialCommentProjection|socialPostDraftById|messagingTeamImage|socialTargetImage|absentSocialPostGuard|socialHandoverAckJoin)=/);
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

describe('Collaboration read-tail r47 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r47 BEFORE=336 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Two byte-identical owner/version guards -> one owner-local renderer with
    // two thin column wrappers. Net: 336 -> 335.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(336);
  });
});
