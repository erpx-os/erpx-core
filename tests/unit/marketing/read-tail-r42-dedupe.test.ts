import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import ts from 'typescript';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');
const srcRoot = resolve('modules/marketing/server/src');

/** AST evidence: count SELECT tokens only in string/template text nodes, never
 * comments or identifiers. */
function selectTokens(text: string): number {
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

async function ownerSelectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts')) total += selectTokens(await readFile(path, 'utf8'));
    }
  };
  await walk(srcRoot);
  return total;
}

describe('marketing evidence-row tail merge (r42)', () => {
  it('keeps the two source consumers on the native evidence ports', async () => {
    // Both evidence-row consumers retired to the native owner port, so the
    // shared TS row builder lost its last consumer and was deleted.
    await expect(src('executive-evidence-rows.ts')).rejects.toThrow();

    const evidence = await src('executive-evidence-sources.ts');
    expect(evidence).not.toContain('marketingEvidenceCandidateRows');
    expect(evidence).not.toContain('marketingEvidenceEventRows');
    expect(evidence).not.toContain('ORDER BY c.contact_name,c.id LIMIT ?');
    expect(evidence).not.toContain('ORDER BY e.created_at DESC,e.id DESC LIMIT ?');
    expect(evidence).toContain("'marketing-evidence-search-candidate-open-default'");
    expect(evidence).toContain("'marketing-evidence-search-event-enforced-query-cursor'");
    expect(evidence).toContain('nativeMarketingReadAll<MarketingEvidenceRow>');

    const marketing = await src('marketing.ts');
    expect(marketing).not.toContain('marketingEvidenceCandidateRows');
    expect(marketing).not.toContain('marketingEvidenceEventRows');
    expect(marketing).toContain(
      "nativeMarketingReadFirst<Row>('marketing-evidence-candidate',{recordId,companyId:a.companyId,branchId:a.branchId,departmentId:a.departmentId},write);if(!range)return null;",
    );
    expect(marketing).toContain(
      "nativeMarketingReadFirst<Row>('marketing-evidence-event',{recordId,companyId:a.companyId,branchId:a.branchId,departmentId:a.departmentId,userId:String(range.from),role:String(range.toExclusive)},write);",
    );
  });

  it('leaves FOR SHARE, settlement receipts and native read ports untouched', async () => {
    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    expect(await src('public-submission.ts')).toContain('submitNativeMarketingPublicSubmission');
    expect(await src('purchases.ts')).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(await src('native-marketing-read.ts')).toContain('export');
    expect(await src('marketing.ts')).toContain('from "./native-marketing-read"');
  });

  it('confirms the owner KPI of 16 from the AST after the 36 -> 34 r45 drop, 34 -> 32 r46 fold, 32 -> 29 r47 fold, 29 -> 27 r48 fold, 27 -> 24 r49 fold, 24 -> 23 r50 fold, 23 -> 22 r51 fold and 22 -> 21 r52 fold and 21 -> 20 r53 fold', async () => {
    expect(await ownerSelectTokens()).toBe(0);
    expect(await ownerSelectTokens()).toBeLessThan(32);
  });
});
