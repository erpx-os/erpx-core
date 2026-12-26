import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, 'adapters', f), 'utf8');
const facts = src('operations-handover-facts.ts');
const receipts = src('handover-receipts.ts');
const planner = src('notification_statement.rs');
const plannerSql = (kind: string): string => {
  const start = planner.indexOf(`"${kind}" =>`);
  if (start < 0) throw new Error(`MISSING_KIND:${kind}`);
  const m = /=>\s*\{\s*("(?:[^"\\]|\\.)*")\s*\}/.exec(planner.slice(start, start + 8192));
  if (!m) throw new Error(`MISSING_BLOCK:${kind}`);
  return JSON.parse(m[1]) as string;
};

describe('Social-post handover read family on the native planner', () => {
  it('planner owns the three retired SQL heads byte for byte', () => {
    expect(plannerSql('social_handover_recipients')).toBe('SELECT user_id FROM social_post_participants WHERE post_id=? AND user_id<>?');
    expect(plannerSql('social_handover_task_origin_absent')).toBe('AND NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id)');
    expect(planner).toContain('"social_handover_acknowledgements"');
    expect(planner).toContain('"SELECT user_id FROM social_handover_acknowledgements\\n    WHERE post_id=? AND post_version=? AND user_id IN ({placeholders})"');
  });

  it('adapter sends only kind + ordered values and composes the owner fragment', () => {
    expect(facts).toContain("ownerRead(database, 'system', 'social_handover_recipients', [postId, author_id])");
    expect(facts).toContain("ownerRead(database, 'system', 'social_handover_acknowledgements', [postId, version, ...ids])");
    expect(facts).toContain("nativeOwnerReadAll<{\n                id: string;\n                version: number;\n            }>(database, companyId, 'operations_handover_view_versions', [companyId, ...ids])");
    expect(facts).not.toContain('nativeInboxSqlFragment');
    expect(facts).not.toContain('SELECT user_id FROM social_post_participants WHERE post_id=?');
    expect(facts).not.toContain('SELECT user_id FROM social_handover_acknowledgements\n');
    expect(facts).not.toContain('AND NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id)');
  });

  it('handover receipts adapter carries no retired statement word', () => {
    expect(receipts).toContain("'readable_handover_receipts'");
    expect(receipts).not.toMatch(/\bSELECT\b/);
  });

  it('retires the draft reader consumer and retains the planner arm byte for byte', () => {
    expect(facts).not.toContain('nativeOwnerReadFirst');
    expect(facts).not.toContain('operations_handover_draft_read');
    expect(plannerSql('operations_handover_draft_read')).toBe('SELECT body,participants_json,sources_json,published_post_id FROM social_post_drafts\n    WHERE id=? AND company_id=? AND author_id=?');
    expect(facts).not.toContain("socialPostDraftById('body,participants_json,sources_json,published_post_id'");
    expect(facts).not.toContain("'handover_ack_insert'");
    expect(facts).not.toContain('handover-recipient');
  });
});

describe('retirement:ts-statements', () => {
  it('drops 300 -> 297 with the handover read family retired', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBe(0);
    expect(total).toBeLessThan(300);
  });
});
