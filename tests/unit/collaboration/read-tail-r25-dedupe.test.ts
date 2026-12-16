import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const planner = readFileSync(resolve(adapters, 'notification_statement.rs'), 'utf8');
const home = readFileSync(resolve(adapters, 'social-home.ts'), 'utf8');
// Byte-identical Social draft-field existence guards that appeared at two
// read sites in social-home.ts. They now resolve through closed native owner
// read kinds; the SQL bytes, single bind and lock semantics stay in place.
const COMMENT = 'SELECT 1 FROM social_post_drafts WHERE id=? AND comment_parent_post_id IS NOT NULL';
const RICH = 'SELECT 1 FROM social_post_drafts WHERE id=? AND rich_content_json IS NOT NULL';
const INLINE = 'SELECT 1 FROM social_post_drafts WHERE id=? AND ';

describe('Collaboration read-tail r25 native draft-field read family', () => {
  test('the owner planner keeps both retired literals byte-identical', () => {
    expect(planner).toContain(`"social_home_draft_comment_exists" => "${COMMENT}"`);
    expect(planner).toContain(`"social_home_draft_rich_exists" => "${RICH}"`);
    // Each owner read contributes exactly one SELECT; the varying tail adds none.
    expect(COMMENT.split('SELECT ').length - 1).toBe(1);
    expect(RICH.split('SELECT ').length - 1).toBe(1);
  });

  test('the adapter sends only the kind and ordered value, and no inline literal remains', () => {
    expect(home).toContain("nativeOwnerReadFirst<Record<string, unknown>>(db, 'system', 'social_home_draft_comment_exists', [id])");
    expect(home).toContain("nativeOwnerReadFirst<Record<string, unknown>>(db, 'system', 'social_home_draft_rich_exists', [id])");
    expect(home).not.toContain(INLINE);
  });

  test('keeps the emitted SQL read-only and leaves FOR UPDATE / lock semantics untouched', () => {
    const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
    for (const sql of [COMMENT, RICH]) expect(sql).not.toMatch(lockRe);
    for (const line of planner.split('\n').filter(l => l.includes('social_home_draft_') && l.includes('=>'))) {
      expect(line).not.toMatch(lockRe);
    }
  });

  test('bind order at the two former inline call sites is unchanged', () => {
    expect(home).toContain("'social_home_draft_comment_exists', [id])");
    expect(home).toContain("'social_home_draft_rich_exists', [id])");
  });
});

describe('Collaboration read-tail r25 retirement check', () => {
  test('retirement:ts-statements stays strictly below the BEFORE=406 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r25 deduped the 2x byte-identical draft-field guard prefix into one shared
    // fragment; this family has since moved to the native owner read registry.
    expect(total).toBeLessThanOrEqual(403);
    expect(total).toBeLessThan(406);
  });
});
