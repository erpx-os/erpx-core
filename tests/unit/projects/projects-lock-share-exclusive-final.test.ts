import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const adapters = resolve(__dirname, '../../../modules/projects/server/src/adapters');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

describe('Projects lock share-exclusive FINAL cutover', () => {
  test('bridge export is deleted and consumers use the exact wire literal', () => {
    const bridge = src('native-projects-read.ts');
    expect(bridge).not.toContain('PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE');
    expect(bridge).not.toContain('export const PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE');
    for (const name of ['purchases.ts', 'people-evaluation-facts.ts', 'social-purchase-sources.ts']) {
      const text = src(name);
      expect(text, name).toContain("'projects_lock_project_members_share_exclusive'");
      expect(text, name).not.toContain('PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE');
    }
    expect(src('purchases.ts')).toContain("nativeProjectLock('projects_lock_project_members_share_exclusive',[],database)");
    expect(src('people-evaluation-facts.ts')).toContain("nativeProjectLock('projects_lock_project_members_share_exclusive',[],database)");
    expect(src('social-purchase-sources.ts')).toContain("nativeProjectLock('projects_lock_project_members_share_exclusive',[],database)");
  });
});
