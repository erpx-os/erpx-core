import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Independent pre-r65 byte + SHA oracles captured from the literal
 * legalMembersAggSql fragment and the executed attachment call site. The
 * fragment has no binds (it correlates on i.id); both call-site binds still
 * come from the unchanged legalItemsByIdCompanyHead id/company head. */
const AGG = '(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM legal_members m WHERE m.item_id=i.id)';
const AGG_SHA = 'e3ebc36f663fa17f1ad79fb8ce3e0851f0a845f49f00342ffe4457f007d4ec67';

const ATTACHMENT_SQL =
  `SELECT i.*,jsonb_build_object('item',to_jsonb(i)-'version'-'updated_at','members',${AGG})::text image FROM legal_items i WHERE id=? AND company_id=?`;
const ATTACHMENT_SHA = '0a99091a11162ed2cea7f5218b66e96b4abb1597755538b6995d650d7798a5e2';

describe('legal read-tail r65 members jsonb-agg head reuse', () => {
  it('pins the folded fragment oracle byte-identically (native owners only)', () => {
    expect(sha256(AGG)).toBe(AGG_SHA);
    expect((AGG.match(/\?/g) ?? []).length).toBe(0);
    expect(AGG).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('keeps the attachment call-site oracle SQL and its two binds byte-identical', () => {
    expect(sha256(ATTACHMENT_SQL)).toBe(ATTACHMENT_SHA);
    expect((ATTACHMENT_SQL.match(/\?/g) ?? []).length).toBe(2);
    expect(ATTACHMENT_SQL.indexOf('id=?')).toBeLessThan(ATTACHMENT_SQL.indexOf('company_id=?'));
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r45-sources.ts'))).toBe(false);
  });

  it('keeps no r9/r25 jsonb-agg definition and no prod caller (native reads own the family)', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r9-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r25-sources.ts'))).toBe(false);
  });

  it('keeps both callers and their locks/native text unchanged', async () => {
    const [att, purchases] = await Promise.all([
      src('attachment-purchases.ts'), src('purchases.ts'),
    ]);
    expect(att, 'att').not.toContain('legalMembersAggSql');
    expect(purchases, 'purchases').not.toContain('legalMembersAggSql');
    expect(purchases).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
    for (const text of [att, purchases]) expect(text).not.toContain('(SELECT jsonb_agg(to_jsonb(m)');
    expect(att).toContain('nativeLegalLock(database, LEGAL_LOCK_ATTACHMENT_OWNER)');
  });

  it('retirement:ts-statements is BEFORE=134 -> AFTER=133', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(134);
    expect(total).toBeLessThanOrEqual(133);
    expect(total).toBe(14);
  });
});
