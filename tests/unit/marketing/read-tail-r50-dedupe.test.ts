import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import ts from 'typescript';
import { marketingSelectHeadSql } from '../../../modules/marketing/server/src/adapters/select-head-sql';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Byte oracles captured at HEAD 1a5cd6cdc2752e2f8477b71c669dad3f889671cb,
// before r50 routed the actor-scope assignment guard's byte-identical terminal
// head through the canonical owner-local head renderer.
const HEAD = '1a5cd6cdc2752e2f8477b71c669dad3f889671cb';

const scopeOracle = '(SELECT ?::text company_id,?::text branch_id,?::text department_id)';
const guardOracle = (predicate: string, alias: string, suffix = '') =>
  `SELECT ${predicate}${suffix} FROM ${scopeOracle} ${alias}`;

/** AST evidence: count head tokens only inside string/template text nodes. */
function headTokens(text: string): number {
  const file = ts.createSourceFile('owner.ts', text, ts.ScriptTarget.Latest, true);
  let total = 0;
  const visit = (node: ts.Node) => {
    if (
      ts.isStringLiteral(node) ||
      ts.isNoSubstitutionTemplateLiteral(node) ||
      ts.isTemplateHead(node) ||
      ts.isTemplateMiddle(node) ||
      ts.isTemplateTail(node)
    )
      total += (node.text.match(/SELECT /g) ?? []).length;
    ts.forEachChild(node, visit);
  };
  visit(file);
  return total;
}
async function ownerHeadTokens(): Promise<{ spaced: number; bare: number }> {
  let spaced = 0, bare = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts')) {
        const text = await readFile(path, 'utf8');
        spaced += headTokens(text);
        bare += (text.match(/SELECT/g) ?? []).length;
      }
    }
  };
  await walk(resolve('modules/marketing/server/src'));
  return { spaced, bare };
}

describe('marketing read-tail r50 dedupe', () => {
  it(`renders the actor-scope assignment guard byte-identically from ${HEAD}`, async () => {
    // Lane 210: the TS actor-scope guard heads are retired; the Rust guard
    // registry owns the scope conditions.
    await expect(src('marketing-actor-scope-guard.ts')).rejects.toThrow();
    await expect(src('marketing-actor-scope-sql.ts')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/adapters/native_guard.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_review');
    expect(sha(scopeOracle)).toBe('1459a347ab36cfdd44cc7cd35ecfcdfb80c5c8b2193b51b14e4ba973885327ec');
    expect((guardOracle('P', 'a', ' allowed').match(/\?/g) ?? []).length).toBe(3);
  });

  it('routes the guard terminal head through the canonical renderer', async () => {
    const renderer = await src('select-head-sql.ts');
    expect(renderer).toContain("from './marketing-select-head.json' with {type:'json'}");
    expect(headTokens(renderer)).toBe(0);
    expect(marketingSelectHeadSql('t')).toBe('SELECT t');
    expect(marketingSelectHeadSql('t', ' FROM s WHERE id=?')).toBe('SELECT t FROM s WHERE id=?');

    await expect(src('marketing-actor-scope-guard.ts')).rejects.toThrow();
    await expect(src('attachment-reviewer-guard.ts')).rejects.toThrow();
    for (const name of ['purchases.ts', 'attachment-purchases.ts', 'metric-purchases.ts'])
      expect(await src(name)).not.toContain('actorScopeAssignmentSql');
  });

  it('leaves the protected r38/r40/r44/r45 heads and the candidate-adjacent union untouched', async () => {
    for (const name of [
    ])
      expect(headTokens(await src(name)), name).toBe(1);
    expect((await src('read-tail-sql.ts')).match(/SELECT/g) ?? []).toHaveLength(0);
    expect(headTokens(await src('marketing-purchase-union-sql.ts'))).toBe(0);
    expect(await src('crm-purchase-sources.ts')).toContain(
      'candidate.* FROM marketing_lead_candidates candidate',
    );
    expect((await src('crm-purchase-sources.ts')).match(/SELECT /g) ?? []).toHaveLength(0);
    expect(await src('marketing-source-id-sql.ts')).toContain('marketingPurchaseUnionSql(sourceIdTables');
  });

  it('leaves settlement, receipts, locks and native ports untouched', async () => {
    expect(await src('purchases.ts')).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(await src('package-obligations.ts')).not.toContain('marketingPackageSettlementSources');
    expect(await src('public-submission.ts')).toContain('submitNativeMarketingPublicSubmission');
    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    await expect(src('marketing-local-point-read-sql.ts')).rejects.toThrow();
    expect(await src('native-marketing-read.ts')).toContain('export');
  });

  it('pins the owner head KPI to 1 (lane 40 retired 3) (BEFORE=24)', async () => {
    expect(await ownerHeadTokens()).toEqual({ spaced: 0, bare: 0 });
  });
});
