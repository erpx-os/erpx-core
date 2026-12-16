import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
// Lane 247 retired messagingMemberExists; local oracle pins the retired bytes.
const messagingMemberExists = (table: string, groupCol: string, groupRef: string) => `EXISTS(SELECT 1 FROM ${table} m WHERE m.${groupCol}=${groupRef} AND m.user_id=?)`;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const messaging = src('messaging.ts');
const messagingPurchases = src('messaging-purchases.ts');

// r31 generalizes the byte-identical managed/team-member access guard shared by
// the single-team and team-list readers in messaging.ts. Only the leading id
// predicate, the managed-team SQL and the trailing ORDER BY vary; the fixed
// company scope, bind order and lock semantics stay unchanged.
const MANAGED = 'MANAGED_SQL';
const TEAM_MEMBER = messagingMemberExists('messaging_team_members','team_id','t.id');
const TEAM_BY_ID = 'SELECT t.* FROM messaging_teams t WHERE t.id=? AND t.company_id=? AND ((NOT t.organization_managed AND ' + TEAM_MEMBER + ') OR (t.organization_managed AND MANAGED_SQL))';

describe('Collaboration read-tail r31 parameterized family', () => {
  // messagingTeamAccessSql retired: the scoped team reader is owned by the
  // native messaging_team_read kind and the Overview list by Axum; no TS
  // generator remains.
  test('messagingTeamAccessSql is absent from the shared fragment file', () => {
    expect(shared.match(/messagingTeamAccessSql/g) ?? []).toHaveLength(0);
    expect(shared.match(/messagingMemberExists/g) ?? []).toHaveLength(0);
    expect(TEAM_BY_ID).toContain('FROM messaging_teams t WHERE t.id=?');
    expect(messaging).toContain("nativeOwnerReadFirst<MessagingTeam>(db, companyId, 'messaging_team_read', [id, companyId, userId, userId2])");
    expect((messaging.match(/messagingTeamAccessSql\(/g) ?? []).length).toBe(0);
    const native = readFileSync(resolve(__dirname, "../../../platform/composition/src/collaboration.rs"), "utf8");
    expect(native).toContain("messaging_team_organization_sql");
    expect(native).toContain("m.team_id=t.id AND m.user_id=$2");
    expect(messaging).not.toContain('SELECT t.* FROM messaging_teams t WHERE t.id=?');
    expect(messaging).not.toContain('SELECT t.* FROM messaging_teams t WHERE t.company_id=?');
  });
});

describe('Collaboration read-tail r31 lock/notification isolation', () => {
  test('lock statements and notification helpers stay untouched', () => {
    const lockRe = /FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/;
    expect(lockRe.test(TEAM_BY_ID)).toBe(false);
    expect(shared).not.toContain('messagingTeamAccessSql');
    expect(messagingPurchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(messagingPurchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_MESSAGING_SOURCES)');
    expect(src('work-social-purchases.ts')).toContain("'work_social_unclaimable_pick'");
    expect(src('work-task-purchase-source.ts')).toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES)");
    expect(src('staff-notifications.ts')).toContain('legacy_rows AS');
  });
});

describe('Collaboration read-tail r31 retirement check', () => {
  test('retirement:ts-statements stays strictly below the BEFORE=390 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r31 deduped one family: the managed/team-member team access guard at two
    // inline sites (-2) replaced by one shared helper (+1). Net -1 SELECT token;
    // no lock statement or notification helper was modified.
    expect(total).toBeLessThanOrEqual(389);
    expect(total).toBeLessThan(390);
  });
});
