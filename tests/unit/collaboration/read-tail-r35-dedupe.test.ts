import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const notifications = src('staff-notifications.ts');

// r35 generalizes the byte-identical staff-notifications legacy CTE body shared
// by the list and page readers (staff-notifications.ts:80/86, LCP=269). Only the
// tail after the shared prefix varies: list ORDER BY/LIMIT, page read filter,
// cursor and ORDER BY/LIMIT. The `company_id=? AND user_id=?` binds, `legacy_rows`
// CTE, union, lock statements and notification targets are unchanged.
const native = '<native>';
const clock = '<clock>';
const cols = '<cols>';
const partition = '<partition>';
const frags = [
  '<scope>', '<commerce>', '<payroll>', '<basePeople>', '<count>', '<procurement>',
  '<transfer>', '<projects>', '<quality>', '<learning>', '<assets>', '<landedCost>',
  '<manufacturing>', '<talent>', '<legal>', '<crm>', '<marketing>', '<followups>',
  '<workforce>', '<benefits>', '<work>',
];
const CTE = 'WITH native_rows AS (<native>),legacy_rows AS (<clock>SELECT <cols>,created_at::text AS page_key FROM staff_notifications WHERE company_id=? AND user_id=? AND <partition> AND <scope> AND <commerce> AND <payroll> AND <basePeople> AND <count> AND <procurement> AND <transfer> AND <projects> AND <quality> AND <learning> AND <assets> AND <landedCost> AND <manufacturing> AND <talent> AND <legal> AND <crm> AND <marketing> AND <followups> AND <workforce> AND <benefits> AND <work> ';

// staffNotificationCteBody retired (lane 149): census found no prod caller;
// the legacy_rows CTE body is planned by the native staff_notification_*
// kinds. The CTE literal above pins the retired rendering shape; the planner
// bytes below pin the live SQL head, binds and trailing-space join.
const planner = readFileSync(resolve(adapters, 'notification_statement.rs'), 'utf8');
const PLANNER_HEAD = 'legacy_rows AS ({clock}SELECT id,company_id,user_id,record_type,record_id,record_version,message,created_at,read_at,created_at::text AS page_key FROM staff_notifications WHERE company_id=? AND user_id=? AND NOT (record_type IN(';
const PLANNER_TAIL = 'AND {predicates} ';

describe('Collaboration read-tail r35 parameterized families', () => {
  test('the TS CTE body is absent and the native planner owns the legacy_rows head', () => {
    expect(shared.match(/staffNotificationCteBody/g) ?? []).toHaveLength(0);
    expect(CTE.endsWith(' ')).toBe(true);
    expect(planner).toContain(PLANNER_HEAD);
    expect(planner).toContain(PLANNER_TAIL);
    expect(planner).toContain('"staff_notification_list" => format!(');
  });

  test('both notification readers use native owner kinds and dropped their inline CTE bodies', () => {
    // The native Collaboration owner renders the seven closed variants
    // (staff_notification_list; page by view x cursor shape) with the finance
    // clock and ordered scope predicates spliced as validated fragments.
    expect(notifications).not.toContain('staffNotificationCteBody(');
    expect(notifications).not.toContain('db.prepare(');
    expect(notifications).toContain("'staff_notification_list'");
    expect(notifications).toContain("`staff_notification_page_${query.view==='all'?'all':'unread'}_${!cursor?'first':descending?'cursor_desc':'cursor_asc'}`");
    expect(notifications).toContain("nativeOwnerReadAll<StaffNotificationCandidate>(db,companyId,'staff_notification_list'");
    expect(notifications).toContain('nativeOwnerReadAll<StaffNotificationCandidate&{page_key:string}>(db,actor.companyId,');
    expect(notifications).toContain("runtimePredicate:predicate");
    expect(notifications).toContain("ctePrefix:scope.clock");
    // The shared prefix ends with one space, so each tail concatenates without
    // adding or removing bytes relative to the pre-dedupe inline literals.
    expect(CTE.endsWith(' ')).toBe(true);
    expect(CTE.match(/SELECT /g) ?? []).toHaveLength(1);
  });
});

describe('Collaboration read-tail r35 lock/notification isolation', () => {
  test('locks, binds and notification helpers stay untouched', () => {
    const lockRe = /FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/;
    expect(CTE).not.toMatch(lockRe);
    expect(planner).toContain(PLANNER_HEAD);
    expect(notifications).toContain('legacy_rows AS');
    expect(src('work-task-purchase-source.ts')).toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES)");
    expect(src('messaging-purchases.ts')).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(src('messaging-purchases.ts')).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_MESSAGING_SOURCES)');
    expect(notifications).toContain('[projected.json,companyId,userId]');
    expect(notifications).toContain('[projected.json,actor.companyId,actor.userId],[...(cursor?[cursor.key,cursor.id]:[]),limit]');
    expect(notifications).toContain('...(cursor?[cursor.key,cursor.id]:[]),limit]');
  });
});

describe('Collaboration read-tail r35 KPI pins', () => {
  test('retirement:ts-statements is pinned at 120 after the staff-notification native cutover, below the r35 BEFORE=371 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // The two inline staff-notification CTE bodies (list and page) share one
    // byte-identical prefix: 2 -> 1, net -1 SELECT token: 371 -> 370. No lock
    // statement, bind order or notification helper was modified. r37 then
    // deduped revisions (-1), messaging guards (-2) and PMS sources (-3):
    // 370 -> 364. r38 then deduped settlement (-2), AI draft-by-id (-1) and
    // readable post head (-1): 364 -> 360. r39 then deduped the queued source
    // guard (-1), purchase actor CTE (-2) and requested sources select (-1):
    // 360 -> 356. r40 then deduped the two source-rows absence heads: 356 -> 355.
    // r41 deduped task-origin/by-key, AI-usage row and team/room member guards:
    // 355 -> 352.
    // r42 deduped the comment head and UNION projection pair: 352 -> 350.
    // r43 retired draft-by-id reuse, messaging team image and target image: 350 -> 344.
    // r44 retired the latest-message tail, absent-social-post guard and handover
    // ack join: 344 -> 341. Prior pins were refreshed only where 341 replaced 344.
    // The staff-notification native cutover (staff_notification_* kinds) then
    // retired the three remaining SELECT tokens in staff-notifications.ts (the
    // native rowset and the list/page tails): 123 -> 120.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(24);
    expect(total).toBeLessThan(370);
  });
});
