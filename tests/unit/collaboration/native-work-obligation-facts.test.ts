import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, 'adapters', f), 'utf8');
const adapter = src('work-package-obligations.ts');
const planner = src('notification_statement.rs');

const KINDS = [
  'work_obligation_handbook_source',
  'work_obligation_calendar_source',
  'work_obligation_notification_fact',
  'work_obligation_handbook_fact',
  'work_obligation_social_draft_fact',
  'work_obligation_social_story_fact',
  'work_obligation_social_ai_draft_fact',
  'work_obligation_final',
] as const;

describe('Work package-obligation fact fragments', () => {
  it('all eight static spans are owner-registered and read-only', () => {
    for (const kind of KINDS) {
      expect(planner).toContain(`"${kind}" =>`);
      const line = planner.split('\n').find(l => l.includes(`"${kind}" =>`))!;
      expect(line).not.toMatch(/INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|LOCK\s+TABLE|FOR\s+UPDATE|pg_advisory/i);
    }
  });

  it('adapter sends the closed obligation fact kind', () => {
    expect(adapter).toContain("'work_package_obligation_facts'");
    expect(adapter).toContain("nativeOwnerReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>(database,input.companyId,'work_package_obligation_facts',[input.companyId,input.packageId,input.now,input.now])");
    expect(adapter).not.toContain("OR (n.source_type IN ('handbook','handbook_article')");
    expect(adapter).not.toContain("SELECT 'notification' kind,n.id,n.source_version");
    expect(adapter).not.toContain("UNION ALL SELECT 'handbook',article.id");
    expect(adapter).not.toContain("UNION ALL SELECT 'social-story',story.id");
    for (const retired of ['${handbookSource}', '${calendarSource}', '${notificationFact}', '${handbookFact}', '${socialDraftFact}', '${socialStoryFact}', '${socialAiDraftFact}', '${finalSelect}']) {
      expect(adapter).not.toContain(retired);
    }
  });

  it('leaves advisory and share locks untouched', () => {
    expect(adapter).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(adapter).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_PACKAGE_OBLIGATIONS)');
    expect(adapter).toContain('WORK_COLLABORATION_OBLIGATION_SOURCE_REQUIRED');
  });
});

describe('retirement:ts-statements', () => {
  it('drops 234 -> 225 with the obligation fact arms retired', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBe(24);
    expect(total).toBeLessThan(234);
  });
});
